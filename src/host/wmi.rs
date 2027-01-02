//! 읽기 전용 로컬 WMI. COM 객체는 조회 스레드 밖으로 보내지 않는다.
use windows::{
    Win32::System::{Com::*, Ole::*, Variant::*, Wmi::*},
    core::{BSTR, HSTRING, Result},
};
pub struct Com;
impl Com {
    pub fn init() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .ok()
                .map(|_| Self)
        }
    }
    pub fn connect(&self, ns: &str) -> Result<Db> {
        unsafe {
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let b = BSTR::new();
            let svc = loc.ConnectServer(&ns.into(), &b, &b, &b, 0, &b, None)?;
            CoSetProxyBlanket(
                &svc,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            Ok(Db(svc))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
pub struct Db(IWbemServices);
pub struct Row(IWbemClassObject);
impl Db {
    pub fn rows(&self, sql: &str) -> Option<Vec<Row>> {
        if super::cancelled() {
            return None;
        }
        let mut out = vec![];
        unsafe {
            let rows = self
                .0
                .ExecQuery(
                    &"WQL".into(),
                    &sql.into(),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;
            let since = std::time::Instant::now();
            loop {
                if super::cancelled() || since.elapsed().as_secs() >= 2 {
                    return None;
                }
                let mut buf = [None];
                let mut count = 0;
                let hr = rows.Next(1500, &mut buf, &mut count);
                if hr.0 == WBEM_S_FALSE.0 && count == 0 {
                    return Some(out);
                }
                if hr.is_err() || count != 1 || out.len() >= 8192 {
                    return None;
                }
                out.push(Row(buf[0].take()?));
            }
        }
    }
    pub fn one(&self, table: &str) -> Option<Row> {
        self.rows(&format!("SELECT * FROM {table}"))?.pop()
    }
}
impl Row {
    fn get(&self, key: &str) -> Option<VARIANT> {
        let mut val = VARIANT::default();
        unsafe {
            self.0
                .Get(&HSTRING::from(key), 0, &mut val, None, None)
                .ok()?;
        }
        (!matches!(val.vt(), VT_EMPTY | VT_NULL)).then_some(val)
    }
    pub fn text(&self, key: &str) -> String {
        self.get(key)
            .and_then(|v| BSTR::try_from(&v).ok())
            .map(|s| s.to_string().replace(['\n', '\r'], " "))
            .unwrap_or_else(|| "미확인".into())
    }
    pub fn num(&self, key: &str) -> Option<u64> {
        self.text(key).parse().ok()
    }
    pub fn mib(&self, key: &str) -> String {
        self.num(key).map_or("미확인".into(), |n| {
            format!("{:.1}", n as f64 / 1048576.)
        })
    }
    pub fn flag(&self, key: &str) -> &'static str {
        yes(self.get(key).and_then(|v| bool::try_from(&v).ok()))
    }
    pub fn integrity(&self, key: &str) -> Option<bool> {
        let v = self.get(key)?;
        if v.vt().0 != VT_ARRAY.0 | VT_I4.0 {
            return None;
        }
        unsafe {
            let a = v.Anonymous.Anonymous.Anonymous.parray;
            if a.is_null() || SafeArrayGetDim(a) != 1 || SafeArrayGetElemsize(a) != 4 {
                return None;
            }
            for i in SafeArrayGetLBound(a, 1).ok()?..=SafeArrayGetUBound(a, 1).ok()? {
                let mut item = 0i32;
                SafeArrayGetElement(a, &i, (&raw mut item).cast()).ok()?;
                if item == 2 {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}
pub fn yes(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "예",
        Some(false) => "아니요",
        None => "미확인",
    }
}
