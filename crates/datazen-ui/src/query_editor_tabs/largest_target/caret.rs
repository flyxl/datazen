// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from DataZen 5fc019e2962b4750e5dd62fa1b7162ca0e50a8df:
// extension-points/sql-editor/statementRanges.ts and React resolveExecutionTarget.ts.
// Private decision oracle; never directly usable to execute SQL.

fn has_executable(s:&[u16], from:usize,to:usize)->bool{
    let mut i=from;
    while i<to{
        let c=s[i];
        let next=if i+1<to{s[i+1]}else{0};
        if ws(c){i+=1;continue;}
        if (c==45&&next==45)||c==35{while i<to&&s[i]!=10{i+=1}continue;}
        if c==47&&next==42{
            i+=2;while i+1<to&&(s[i],s[i+1])!=(42,47){i+=1}i=to.min(i+2);continue;
        }
        if matches!(c,39|34|96|91){
            i+=1;
            while i<to{
                // Intentional pinned behavior: opener '[' is also the
                // initial equality test here, unlike the boundary scanner.
                if s[i]==c{
                    if i+1<to&&(((c==39||c==34)&&s[i+1]==c)||(c==91&&s[i+1]==93)){
                        i+=2;continue;
                    }
                    i+=1;break;
                }
                i+=1;
            }
            continue;
        }
        return true;
    }
    false
}
fn caret_range<'a>(s:&[u16], cursor:usize, spans:&'a [Span], tokens:&[Token])->Option<&'a Span>{
    let valid=||spans.iter().filter(|a|a.content_to>a.content_from);
    let first=valid().next()?;
    for a in valid(){
        if a.from<=cursor&&cursor<=a.to{
            if cursor<a.content_from{
                return Some(valid().find(|b|b.index+1==a.index).unwrap_or(a));
            }
            if tokens.iter().take_while(|t|t.1<=cursor)
                .find(|t|cursor<t.2).is_some_and(|t|t.0.is_comment())
                && !has_executable(s,a.from,a.to){return None;}
            return Some(a);
        }
    }
    if cursor<first.from{return Some(first);}
    valid().take_while(|a|a.to<=cursor).last().or(Some(first))
}
fn trim(s:&[u16])->&[u16]{
    let start=s.iter().position(|&c|!js_space(c)).unwrap_or(s.len());
    let n=s[start..].iter().rposition(|&c|!js_space(c)).map_or(0,|i|i+1);
    &s[start..start+n]
}
#[derive(Debug,Clone,Copy)]
enum Strategy{Current,Largest}
#[derive(Debug,PartialEq,Eq)]
enum Refusal{UnsupportedMetadata,DegradedRanges,InvalidCaret}
#[derive(Debug,PartialEq,Eq)]
struct Decision<'a>{sql:&'a[u16], chosen:Option<usize>, selection:bool, count:usize}

fn resolve<'a>(s:&'a[u16],cursor:usize,sel:&'a[u16],strategy:Strategy,spans:&[Span],tokens:&[Token])
    ->Result<Decision<'a>,Refusal>{
    if cursor>s.len() || (cursor>0&&cursor<s.len()&&matches!(s[cursor-1],0xd800..=0xdbff)
        &&matches!(s[cursor],0xdc00..=0xdfff)){return Err(Refusal::InvalidCaret);}
    if spans.iter().any(|a|a.degraded){return Err(Refusal::DegradedRanges);}
    let selected=trim(sel);
    if !selected.is_empty(){return Ok(Decision{sql:selected,chosen:None,selection:true,count:1});}
    let valid=||spans.iter().filter(|a|a.content_from<a.content_to);
    let count=valid().count();
    let Some(first)=valid().next()else{return Ok(Decision{sql:trim(s),chosen:None,selection:false,count});};
    let mut chosen=caret_range(s,cursor,spans,tokens).unwrap_or(first);
    if matches!(strategy,Strategy::Largest)&& !(chosen.from<=cursor&&cursor<=chosen.to){
        for a in valid(){
            if a.content_to-a.content_from>chosen.content_to-chosen.content_from{chosen=a;}
        }
    }
    Ok(Decision{sql:trim(&s[chosen.from..chosen.to]),chosen:Some(chosen.index),selection:false,count})
}
fn resolve_source<'a>(s:&'a[u16],cursor:usize,sel:&'a[u16],strategy:Strategy)
    ->Result<Decision<'a>,Refusal>{
    let (tokens,_)=scan_boundary(s);
    let spans=base_ranges(s).map_err(|_|Refusal::UnsupportedMetadata)?;
    resolve(s,cursor,sel,strategy,&spans,&tokens)
}
