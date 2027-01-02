//! 한 번의 프로세스 순회에서 얻은 값만 사용한다. 개별 이름과 PID는 로컬 전용.
use std::fmt::Write;
pub const NAMES: [&str; 9] = [
    "브라우저",
    "VMware 호스트",
    "터미널·개발",
    "컴파일·링크",
    "브라우저 시험 후보",
    "Windows 구성 후보",
    "보안·동기화",
    "부스트냥",
    "기타·미확인",
];
pub const FIELDS: [&str; 5] = [
    "전체 CPU %",
    "전용 커밋 MiB",
    "전용 상주 MiB",
    "커밋 변화 MiB",
    "읽기+쓰기 MiB/s",
];
pub type Values = [Option<f64>; 5];
pub fn kind(name: &str, parent: Option<&str>, own: bool) -> usize {
    if own {
        return 7;
    }
    match name.to_ascii_lowercase().as_str() {
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" => {
            if parent.is_some_and(|p| {
                p.eq_ignore_ascii_case("playwright.exe")
                    || p.eq_ignore_ascii_case("chromedriver.exe")
            }) {
                4
            } else {
                0
            }
        }
        "headless_shell.exe"
        | "chrome-headless-shell.exe"
        | "chromedriver.exe"
        | "playwright.exe" => 4,
        "vmware-vmx.exe" => 1,
        "node.exe"
        | "code.exe"
        | "codex.exe"
        | "claude.exe"
        | "windowsterminal.exe"
        | "powershell.exe"
        | "pwsh.exe"
        | "cmd.exe"
        | "python.exe"
        | "devenv.exe" => 2,
        "cargo.exe" | "rustc.exe" | "cl.exe" | "link.exe" | "msbuild.exe" | "lld-link.exe"
        | "clang.exe" | "gcc.exe" | "ninja.exe" => 3,
        "system" | "svchost.exe" | "explorer.exe" | "dwm.exe" | "csrss.exe" | "services.exe"
        | "searchindexer.exe" => 5,
        "msmpeng.exe" | "onedrive.exe" | "dropbox.exe" | "googledrivefs.exe" => 6,
        _ => 8,
    }
}
#[derive(Debug, Default, Clone, Copy)]
pub struct Group {
    pub n: usize,
    pub total: Values,
    missing: [usize; 5],
}
impl Group {
    pub fn complete(&self, index: usize) -> Option<f64> {
        self.total[index].filter(|_| self.missing[index] == 0)
    }
    pub fn resident(&self) -> Option<f64> {
        self.total[2].filter(|_| self.missing[2] == 0)
    }
    pub fn complete_cpu(&self) -> Option<f64> {
        self.total[0].filter(|_| self.missing[0] == 0)
    }
    pub(crate) fn add(&mut self, v: Values) {
        self.n += 1;
        for (i, x) in v.into_iter().enumerate() {
            if let Some(x) = x {
                *self.total[i].get_or_insert(0.) += x
            } else {
                self.missing[i] += 1
            }
        }
    }
    pub fn line(&self, k: usize) -> String {
        let values: Vec<_> = self
            .total
            .iter()
            .enumerate()
            .map(|(i, x)| {
                x.map_or("—".into(), |v| {
                    format!("{v:.2}{}", if self.missing[i] > 0 { "*" } else { "" })
                })
            })
            .collect();
        format!("{}  {}개   {}", NAMES[k], self.n, values.join("  /  "))
    }
}
#[derive(Debug, Default)]
pub struct Book {
    pub groups: [Group; 9],
    // A subset of group 6, never added to its total twice.
    pub sync: Group,
    pub ranks: [Vec<(String, u32, f64)>; 5],
    rest: [Option<f64>; 5],
    pub vm: Vec<(u32, u64)>,
    pub truncated: usize,
}
impl Book {
    pub fn add(&mut self, key: (u32, u64), name: &str, k: usize, v: Values) {
        self.groups[k].add(v);
        if k == 6
            && ["onedrive.exe", "dropbox.exe", "googledrivefs.exe"]
                .iter()
                .any(|x| name.eq_ignore_ascii_case(x))
        {
            self.sync.add(v);
        }
        if k == 1 {
            self.vm.push(key)
        }
        for (i, x) in v.into_iter().enumerate() {
            let Some(x) = x else { continue };
            let r = &mut self.ranks[i];
            let pos = r.partition_point(|(_, pid, y)| *y > x || (*y == x && *pid < key.0));
            if pos >= 5 {
                *self.rest[i].get_or_insert(0.) += x;
                continue;
            }
            r.insert(pos, (name.into(), key.0, x));
            if r.len() > 5 {
                *self.rest[i].get_or_insert(0.) += r.pop().unwrap().2
            }
        }
    }
    pub fn describe(&self, selected: u16) -> String {
        let mut s = format!(
            "확인한 그룹 {}개  ·  선택 {}개  ·  상한 초과 {}개\n",
            self.groups.iter().filter(|g| g.n > 0).count(),
            selected.count_ones(),
            self.truncated
        );
        s.push_str("CPU % / 전용 커밋 / 전용 상주 / 커밋 변화 (MiB) / I/O (MiB/s)\n");
        for (k, g) in self.groups.iter().enumerate() {
            if g.n > 0 || selected & (1 << k) != 0 {
                let _ = writeln!(
                    s,
                    "{} {}",
                    if selected & (1 << k) != 0 {
                        "★"
                    } else {
                        "·"
                    },
                    g.line(k)
                );
            }
        }
        s.push_str("— 미확인  ·  * 일부만 합산. 변화는 직전 표본과 같은 프로세스만 비교합니다.\nVM 프로세스 수와 실행 VM 대수는 다릅니다. 게스트 내부 상태는 알 수 없어요.\n이름은 분류 힌트입니다. I/O에는 파일 외 작업도 포함됩니다.\n");
        for (i, r) in self.ranks.iter().enumerate() {
            let _ = writeln!(s, "\n■ {}   상위 5개까지", FIELDS[i]);
            if r.is_empty() {
                s.push_str("미확인\n")
            }
            for (name, pid, x) in r {
                let _ = writeln!(s, "   {x:.2}   {name}  (PID {pid})");
            }
            if let Some(x) = self.rest[i] {
                let _ = writeln!(s, "   나머지 확인값 합계  {x:.2}");
            }
        }
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b04_b05_six() {
        let mut b = Book::default();
        for i in 0..6 {
            b.add(
                (i, 1),
                "chrome.exe",
                0,
                [Some(i as f64), Some(1024. - i as f64), None, None, None],
            );
        }
        assert_eq!(b.ranks[1][0].1, 0);
        assert_eq!(b.ranks[0].len(), 5);
        assert_eq!(b.rest[1], Some(1019.));
        assert_eq!(b.groups[0].n, 6);
        assert_eq!(b.groups[0].total[2], None);
        assert_eq!(kind("chrome.exe", None, false), 0);
        assert_eq!(kind("chrome.exe", Some("chromedriver.exe"), false), 4);
        assert_eq!(kind("node.exe", None, false), 2);
    }
}
