// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from DataZen extension-points GPL-3.0-or-later at
// 5fc019e2962b4750e5dd62fa1b7162ca0e50a8df: statementRanges.ts,
// lineIndex.ts, kindHint.ts. Private pure base ranges, no CodeMirror state.
#[derive(Debug, PartialEq, Eq)]
enum Unsupported { NonAsciiKindCaseMapping }

#[derive(Debug, PartialEq, Eq)]
struct Span {
    from: usize, to: usize, index: usize, content_from: usize, content_to: usize,
    delimiter: Option<(usize,usize)>, first_line: usize, kind: Option<&'static str>, degraded: bool,
}

fn js_space(c:u16)->bool {
    matches!(c,9..=13 | 32 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 |
        0x202f | 0x205f | 0x3000 | 0xfeff)
}
fn id_start(c:u16)->bool { matches!(c,65..=90|97..=122|95) }
fn kw(s:&[u16], at:usize, word:&[u8])->Option<usize>{
    let end=at+word.len();
    s.get(at..end).filter(|a| a.iter().zip(word).all(|(&c,&b)| c==b as u16 || c==(b+32) as u16)).map(|_|end)
}
fn skip_js_ws(s:&[u16], i:usize) -> Option<usize>{
    s.get(i).filter(|&&c| js_space(c)).map(|_|{ let mut n=i;while s.get(n).is_some_and(|&c|js_space(c)){n+=1} n})
}
fn word_end(s:&[u16], i:usize)->bool { !s.get(i).is_some_and(|&c|ident(c)) }
fn degraded(s:&[u16])->bool{
    for i in 0..s.len(){
        if i>0 && ident(s[i-1]) {continue;}
        if kw(s,i,b"DELIMITER").is_some_and(|n|word_end(s,n)){return true;}
        let Some(start)=kw(s,i,b"CREATE").and_then(|n|skip_js_ws(s,n)) else{continue;};
        let after_optional=kw(s,start,b"OR").and_then(|n|skip_js_ws(s,n))
            .and_then(|n|kw(s,n,b"REPLACE")).and_then(|n|skip_js_ws(s,n));
        for at in std::iter::once(start).chain(after_optional) {
            if [b"PROCEDURE".as_slice(),b"FUNCTION",b"TRIGGER"].iter().any(|word|
                kw(s,at,word).is_some_and(|n|word_end(s,n))) {return true;}
        }
    }
    false
}

const START_WORDS:&str="select with insert update delete merge upsert replace create alter drop truncate rename grant revoke begin start commit rollback savepoint release set show reset use describe desc explain call exec execute prepare deallocate copy lock vacuum analyze reindex cluster checkpoint discard listen notify load import export pragma declare fetch move close from do refresh comment optimize";
fn is_exec_start(s:&[u16], i:usize, to:usize)->bool{
    let tail=&s[i..to.min(i+64)];
    let mut j=usize::from(tail.first()==Some(&40));
    while tail.get(j).is_some_and(|&c|js_space(c)){j+=1}
    if !tail.get(j).is_some_and(|&c|id_start(c)){return false;}
    let from=j;
    while tail.get(j).is_some_and(|&c|ident(c)||c==36){j+=1}
    let word:String=tail[from..j].iter().map(|&c|(c as u8 as char).to_ascii_lowercase()).collect();
    START_WORDS.split_ascii_whitespace().any(|w| w==word)
}
fn first_line(s:&[u16], from:usize, to:usize, lines:&[usize])->usize{
    let mut i=from;
    while i<to{
        let c=s[i];
        let n=if i+1<to{s[i+1]}else{0};
        if ws(c) {i+=1;continue;}
        if (c==45&&n==45)||c==35 {while i<to&&s[i]!=10{i+=1}continue;}
        if c==47&&n==42 {
            i+=2;while i+1<to&&(s[i],s[i+1])!=(42,47){i+=1}i=to.min(i+2);continue;
        }
        if matches!(c,39|34|96|91|36){i+=1;continue;}
        return if is_exec_start(s,i,to){lines.partition_point(|&start|start<=i)}else{0};
    }
    0
}
fn kind_hint(s:&[u16], from:usize,to:usize)->Result<Option<&'static str>,Unsupported>{
    let mut i=from;while i<to&&ws(s[i]){i+=1}
    let mut j=i;while j<to&&ident(s[j]){j+=1}
    if i==j{return Ok(None);}
    let word:String=s[i..j].iter().map(|&c|(c as u8 as char).to_ascii_uppercase()).collect();
    let raw_prefix=|n|->Result<String,Unsupported>{
        let raw=&s[i..to.min(i+n)];
        if !raw.iter().all(|&c|c<=127){return Err(Unsupported::NonAsciiKindCaseMapping);}
        Ok(raw.iter().map(|&c|(c as u8 as char).to_ascii_uppercase()).collect())
    };
    Ok(Some(match word.as_str(){
        "WITH"|"SELECT"=>"select", "INSERT"=>"insert","UPDATE"=>"update","DELETE"=>"delete","MERGE"=>"merge",
        "CREATE"|"ALTER"|"DROP"|"TRUNCATE"|"RENAME"|"GRANT"|"REVOKE"=>"ddl",
        "COMMENT" if raw_prefix(16)?.starts_with("COMMENT ON")=>"ddl",
        "BEGIN"|"COMMIT"|"ROLLBACK"|"SAVEPOINT"|"END"=>"transaction",
        "START" if raw_prefix(24)?.starts_with("START TRANSACTION")=>"transaction",
        _=>"other",
    }))
}
fn base_ranges(s:&[u16])->Result<Vec<Span>,Unsupported>{
    if s.is_empty(){return Ok(vec![]);}
    let lines:Vec<_>=std::iter::once(0).chain(s.iter().enumerate().filter_map(|(i,&c)|(c==10).then_some(i+1))).collect();
    let build=|from,to,index,degraded|->Result<Span,Unsupported>{
        let(mut a,mut b)=(from,to);
        while a<b&&ws(s[a]){a+=1}
        while b>a&&ws(s[b-1]){b-=1}
        let delimiter=(b>from&&s[b-1]==59).then(||(b-1,b));
        if b>a&&s[b-1]==59{b-=1;while b>a&&ws(s[b-1]){b-=1}}
        Ok(Span{from,to,index,content_from:a,content_to:b,delimiter,
            first_line:first_line(s,from,to,&lines),kind:kind_hint(s,a,b)?,degraded})
    };
    if degraded(s){return Ok(vec![build(0,s.len(),0,true)?]);}
    let (tokens,_)=scan_boundary(s);
    let mut ends:Vec<_>=tokens.iter().filter_map(|t|(t.0==Kind::Semicolon&&t.3==0).then_some(t.2)).collect();
    if ends.last()!=Some(&s.len()){ends.push(s.len());}
    let mut out=Vec::new();let mut from=0;
    for to in ends{
        if from>=to{continue;}
        if !s[from..to].iter().copied().all(ws){out.push(build(from,to,out.len(),false)?);}
        from=to;
    }
    Ok(out)
}
