//! 플러그인 API 3의 폴더 읽기 (로드맵 UP-6c2, ADR-0039): 화면 묶음의 폴더 골라 새 세션 창이 경로를 채우고 아래 폴더를 보일 때 쓴다.
//! 읽기만 한다 (porchr는 사용자 파일을 만들거나 고치지 않는다: PHILOSOPHY 9번). 경로는 받은 그대로 본다 (`~`·상대 경로는 부르는 쪽이 푼다).
//!
//! - `porchr.fs.realpath(path)` → 실제 경로 (링크·`.`·`..`를 푼 절대 경로), 없으면 nil
//! - `porchr.fs.is_dir(path)` → 폴더인가 (링크면 따라가 본다)
//! - `porchr.fs.dir(path)` → `{ { name, dir }, … }` (이름순, `name`은 디스크의 이름 그대로: NFD일 수 있다, `dir`은 폴더인가: 링크면 따라가 본다),
//!   읽지 못하면 nil과 까닭 글. `.` `..`은 없다

use mlua::{Lua, Table};
use std::path::Path;

/// 폴더 안 하나: (이름, 폴더인가). 링크일 때만 따라가 본다 (파일 종류는 읽을 때 같이 온다)
pub fn entries(path: &str) -> std::io::Result<Vec<(String, bool)>> {
    let mut out: Vec<(String, bool)> = std::fs::read_dir(path)?
        .filter_map(|e| e.ok())
        .map(|e| {
            let dir = match e.file_type() {
                Ok(t) if t.is_symlink() => e.path().is_dir(),
                Ok(t) => t.is_dir(),
                Err(_) => false,
            };
            (e.file_name().to_string_lossy().into_owned(), dir)
        })
        .collect();
    out.sort();
    Ok(out)
}

pub fn install(lua: &Lua, porchr: &Table) -> mlua::Result<()> {
    let fs = lua.create_table()?;
    fs.set("realpath", lua.create_function(|_, p: String| Ok(std::fs::canonicalize(&p).ok().map(|r| r.to_string_lossy().into_owned())))?)?;
    fs.set("is_dir", lua.create_function(|_, p: String| Ok(Path::new(&p).is_dir()))?)?;
    fs.set(
        "dir",
        lua.create_function(|lua, p: String| match entries(&p) {
            Ok(list) => {
                let t = lua.create_table()?;
                for (i, (name, dir)) in list.into_iter().enumerate() {
                    let e = lua.create_table()?;
                    e.set("name", name)?;
                    e.set("dir", dir)?;
                    t.set(i + 1, e)?;
                }
                Ok((Some(t), None))
            }
            Err(e) => Ok((None, Some(e.to_string()))),
        })?,
    )?;
    porchr.set("fs", fs)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이름순, 폴더·링크 폴더는 dir, 파일은 아니다. 없는 폴더는 nil과 까닭
    #[test]
    fn dir_lists_names_and_follows_links_for_dirs() {
        let root = crate::testdir::TestDir::new("fs-api");
        std::fs::create_dir_all(root.join("b/x")).unwrap();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("c.txt"), "").unwrap();
        std::os::unix::fs::symlink(root.join("b"), root.join("d")).unwrap();
        let lua = Lua::new();
        let porchr = lua.create_table().unwrap();
        install(&lua, &porchr).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        lua.globals().set("ROOT", root.to_string_lossy().into_owned()).unwrap();
        let got: String = lua
            .load(r#"
                local out = {}
                for _, e in ipairs(porchr.fs.dir(ROOT)) do out[#out + 1] = e.name .. (e.dir and "/" or "") end
                local none, why = porchr.fs.dir(ROOT .. "/없음")
                out[#out + 1] = tostring(none) .. ":" .. tostring(why ~= nil)
                out[#out + 1] = tostring(porchr.fs.is_dir(ROOT .. "/d")) .. tostring(porchr.fs.is_dir(ROOT .. "/c.txt"))
                out[#out + 1] = tostring(porchr.fs.realpath(ROOT .. "/d/../a") == porchr.fs.realpath(ROOT .. "/a"))
                out[#out + 1] = tostring(porchr.fs.realpath(ROOT .. "/없음"))
                return table.concat(out, " ")
            "#)
            .eval()
            .unwrap();
        assert_eq!(got, "a/ b/ c.txt d/ nil:true truefalse true nil");
    }
}
