//! Synthetic desktop adapter only. No filesystem, credentials or model calls.
use std::{cell::Cell,path::PathBuf,rc::Rc,sync::mpsc::{channel,Receiver}};
use datazen_ui::{AppState,Section};
use datazen_ui_api::{AiSettingsConfig,ColumnFilter,ColumnSort,ConnectionProfile,DesktopAdapter,TablePage};
use rune::{Env,Runtime};
struct Host(Rc<Cell<usize>>);
impl DesktopAdapter for Host {
    fn supports_native_ai_profiles(&self)->bool{true}
    fn read_native_ai_profiles(&self)->datazen_ui_api::native_ai_profiles::NativeAiProfiles{
        Ok(AiSettingsConfig{active_profile_id:String::new(),profiles:vec![],global_instructions:String::new(),prompt_templates:vec![],memory:Default::default(),skills:None})
    }
    fn supports_native_skill_inventory(&self)->bool{true}
    fn begin_native_skill_inventory(&self,path:PathBuf)->Option<Receiver<Result<Vec<String>,()>>>{
        self.0.set(self.0.get()+1);
        let (tx,rx)=channel();
        tx.send(match path.to_str(){Some("/fixture/empty")=>Ok(vec![]),Some("/fixture/rows")=>Ok(vec!["example".into()]),_=>Err(())}).unwrap();
        Some(rx)
    }
    fn list_connections(&mut self)->Result<Vec<ConnectionProfile>,String>{Ok(vec![])}
    fn read_table_page(&mut self,_:&str,_:u32,_:u32,_:Option<&ColumnSort>,_:Option<&ColumnFilter>)->Result<TablePage,String>{Err("unused".into())}
    fn commit_cells(&mut self,_:&str,_:&[(u32,String,String)])->Result<u32,String>{Err("unused".into())}
}
#[test]
fn explicit_inventory_distinguishes_empty_error_rows_and_cancel() {
    let calls=Rc::new(Cell::new(0));
    let mut s=datazen_ui::start_shared_app_state(Some(Box::new(Host(calls.clone()))));
    s.active=Section::Settings; s.set_settings_section("ai");
    let mut rt=Runtime::new(s,datazen_ui::view,(1440.,900.),Env{system_dark:false,scale:1.});
    rt.poll=Some(datazen_ui::app_poll);
    rt.frame(0.);rt.frame(0.05);
    assert_eq!(calls.get(),0);
    for (i, (path, expected)) in [(None,None),(Some("/fixture/empty"),Some("ai-skills-empty")),(Some("/fixture/missing"),Some("ai-skills-unavailable")),(Some("/fixture/rows"),Some("ai-skills-preview-row-0"))].into_iter().enumerate(){
        let(x,y)=rt.find("ai-skills-choose-folder").unwrap();
        rt.pointer_down(x,y);rt.frame(0.02);rt.pointer_up(x,y);rt.frame(0.02);
        assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(path.map(PathBuf::from)).unwrap();
        rt.frame(0.05);rt.frame(0.05);
        assert_eq!(calls.get(),i);
        for key in ["ai-skills-empty","ai-skills-unavailable","ai-skills-preview-row-0"]{assert_eq!(rt.find(key).is_some(),Some(key)==expected);}
    }
    rt.state.set_settings_section("general");rt.frame(0.05);
    rt.state.set_settings_section("ai");rt.frame(0.05);rt.frame(0.05);
    assert!(rt.find("ai-skills-preview-row-0").is_none());
    assert_eq!(calls.get(),3);

    let (x,y)=rt.find("ai-skills-choose-folder").unwrap();
    rt.pointer_down(x,y);rt.frame(0.02);rt.pointer_up(x,y);rt.frame(0.02);
    rt.state.set_settings_section("general");rt.frame(0.05);
    rt.state.set_settings_section("ai");rt.frame(0.05);
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/rows"))).unwrap();
    rt.frame(0.05);
    assert_eq!(calls.get(),3);
    assert!(rt.find("ai-skills-preview-row-0").is_none());
}
