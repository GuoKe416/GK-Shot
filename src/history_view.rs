//! Pagination and background file operations for history. Paths remain stable across page changes.
use std::{collections::HashSet, path::{Path,PathBuf}, sync::mpsc::Receiver};
use crate::history::HistoryItem;

pub const PAGE_SIZE:usize=100;
#[derive(Default)]
pub struct HistoryView {
    pub page:usize,
    pub selecting:bool,
    pub selected:HashSet<String>,
    pub removal:Vec<String>,
    pub delete_original:bool,
    pub export:Option<Vec<PathBuf>>,
    pub job:Option<Receiver<BatchResult>>,
}
pub enum BatchResult {
    Removed {paths:HashSet<String>,failed:usize},
    Exported {copied:usize,failed:usize},
}
impl HistoryView {
    pub fn page_items(&mut self,items:&[HistoryItem],filter:Option<bool>)->(Vec<usize>,usize,usize) {
        let indices:Vec<_>=items.iter().enumerate().filter(|(_,i)|filter.is_none_or(|v|v==i.recording)).map(|(n,_)|n).collect();
        let pages=indices.len().div_ceil(PAGE_SIZE).max(1);
        self.page=self.page.min(pages-1);
        let total=indices.len();
        (indices.into_iter().skip(self.page*PAGE_SIZE).take(PAGE_SIZE).collect(),pages,total)
    }
    pub fn toggle(&mut self,path:&str) {if !self.selected.remove(path) {self.selected.insert(path.into());}}
    pub fn reset_filter(&mut self) {self.page=0;self.selected.clear();}
}
pub fn remove_files(paths:Vec<String>,delete:bool,mut recycle:impl FnMut(&Path)->Result<(),String>)->BatchResult {
    let mut removed=HashSet::new();let mut failed=0;
    for path in paths {
        let result=if !delete {true} else {match Path::new(&path).try_exists() {
            Ok(false)=>true,Ok(true)=>recycle(Path::new(&path)).is_ok(),Err(_)=>false,
        }};
        if result {
            removed.insert(path);
        } else {failed+=1;}
    }
    BatchResult::Removed {paths:removed,failed}
}
pub fn export_files(paths:Vec<PathBuf>,folder:&Path)->BatchResult {
    let mut copied=0;let mut failed=0;
    for source in paths {
        let result=(||->std::io::Result<()> {
            let mut input=std::fs::File::open(&source)?;
            let stem=source.file_stem().unwrap_or_default().to_string_lossy();
            let ext=source.extension().map(|s|format!(".{}",s.to_string_lossy())).unwrap_or_default();
            for n in 0..10000 {
                let name=if n==0 {format!("{stem}{ext}")} else {format!("{stem} ({n}){ext}")};
                let target=folder.join(name);
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
                    Ok(mut output)=>{
                        let result=std::io::copy(&mut input,&mut output).map(|_|());
                        drop(output);
                        if result.is_err() {let _=std::fs::remove_file(&target);}
                        return result;
                    },
                    Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
                    Err(e)=>return Err(e),
                }
            }
            Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists,"Too many duplicate filenames"))
        })();
        if result.is_ok() {copied+=1;} else {failed+=1;}
    }
    BatchResult::Exported {copied,failed}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hundred_items_per_page_filter_and_selection_survive_page_changes() {
        let items:Vec<_>=(0..237).map(|n|HistoryItem {path:format!("{n}.png"),ts:String::new(),w:1,h:1,bytes:1,recording:n%2==0,created_at:0,duration_ms:None}).collect();
        let mut v=HistoryView::default();let (page,pages,total)=v.page_items(&items,None);
        assert_eq!((page.len(),pages,total),(100,3,237));v.toggle(&items[0].path);
        v.page=1;assert_eq!(v.page_items(&items,None).0[0],100);v.toggle(&items[105].path);assert_eq!(v.selected.len(),2);
        v.page=2;assert_eq!(v.page_items(&items,None).0.len(),37);
        v.reset_filter();assert!(v.selected.is_empty());assert_eq!(v.page_items(&items,Some(true)).2,119);
        v.page=999;assert_eq!(v.page_items(&items,Some(false)).0.len(),18);assert_eq!(v.page,1);
        assert_eq!(v.page_items(&[],None),(Vec::new(),1,0));assert_eq!(v.page,0);
    }
    #[test]
    fn exporting_never_overwrites_and_removal_keeps_failed_files_in_history() {
        let root=std::env::temp_dir().join(format!("gk-history-batch-{}",crate::util::now_stamp()));
        let from=root.join("from");let to=root.join("to");std::fs::create_dir_all(&from).unwrap();std::fs::create_dir_all(&to).unwrap();
        let source=from.join("测试.png");std::fs::write(&source,b"new").unwrap();std::fs::write(to.join("测试.png"),b"old").unwrap();
        assert!(matches!(export_files(vec![source.clone()],&to),BatchResult::Exported{copied:1,failed:0}));
        assert_eq!(std::fs::read(to.join("测试.png")).unwrap(),b"old");assert_eq!(std::fs::read(to.join("测试 (1).png")).unwrap(),b"new");
        let paths=vec![source.to_string_lossy().to_string()];
        assert!(matches!(remove_files(paths.clone(),false,|_|panic!("must not delete")),BatchResult::Removed{failed:0,..}));assert!(source.is_file());
        if let BatchResult::Removed {paths,failed}=remove_files(paths.clone(),true,|_|Err("locked".into())) {assert!(paths.is_empty());assert_eq!(failed,1);}
        assert!(matches!(remove_files(paths,true,|p|std::fs::remove_file(p).map_err(|e|e.to_string())),BatchResult::Removed{failed:0,..}));assert!(!source.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
