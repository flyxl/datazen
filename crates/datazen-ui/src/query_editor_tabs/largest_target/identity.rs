// SPDX-License-Identifier: GPL-3.0-or-later
// Intersect an attested oracle decision with independent complete SQLite framing.
// Does not authorize execution.
use std::ops::Range;
#[derive(Debug,PartialEq,Eq)]
enum IdentityError { Stale, Degraded, Nul, InvalidBound, Unattested, Authoritative, Mismatch }
#[derive(Debug,PartialEq,Eq)]
struct Identity { canonical:Range<usize>, payload:Range<usize>, separator:Option<usize> }
fn edges(s:&str,r:Range<usize>)->Range<usize>{
    let text=&s[r.clone()];
    let edge=|c:char|matches!(c,' '| '\t' | '\r' | '\n' | '\x0c');
    let n=text.len()-text.trim_start_matches(edge).len();
    let z=text.trim_end_matches(edge).len().max(n);
    r.start+n..r.start+z
}
fn verified_identity(s:&str, attested:&[u16], span:&Span, frame:impl Fn(&str)->Result<Vec<Range<usize>>,()>)
    ->Result<Identity,IdentityError>{
    if s.as_bytes().contains(&0){return Err(IdentityError::Nul);}
    if span.degraded{return Err(IdentityError::Degraded);}
    if !s.encode_utf16().eq(attested.iter().copied()){return Err(IdentityError::Stale);}
    let mut map=vec![None;attested.len()+1]; let mut offset=0;
    for (byte,c) in s.char_indices(){map[offset]=Some(byte);offset+=c.len_utf16();}
    map[offset]=Some(s.len());
    let p=|n|map.get(n).copied().flatten().ok_or(IdentityError::InvalidBound);
    let (lo,hi)=(p(span.from)?,p(span.to)?);
    let (l,h)=(p(span.content_from)?,p(span.content_to)?);
    let sep=span.delimiter.map(|(a,b)|Ok::<_,IdentityError>((p(a)?,p(b)?))).transpose()?;
    if !(lo<=l&&l<h&&h<=hi)||sep.is_some_and(|(a,b)|h>a||a+1!=b||b>hi||s.as_bytes().get(a)!=Some(&59)){
        return Err(IdentityError::InvalidBound);
    }
    if !base_ranges(attested).map_err(|_|IdentityError::Unattested)?.iter().any(|x|x==span){
        return Err(IdentityError::Unattested);
    }
    let authoritative=frame(s).map_err(|_|IdentityError::Authoritative)?;
    let mut last=0;
    for r in &authoritative{
        if r.start<last||r.start>=r.end||s.get(r.clone()).is_none(){return Err(IdentityError::Authoritative);}
        last=r.end;
    }
    // Compare normalized source coordinates, not text. Comments are never removed.
    let mut matching=authoritative.into_iter().filter(|r|edges(s,r.clone())==(l..h));
    let peer=matching.next().ok_or(IdentityError::Mismatch)?;
    if matching.next().is_some(){return Err(IdentityError::Mismatch);}
    match sep {
        Some((a,_)) if a!=peer.end=>return Err(IdentityError::Mismatch),
        None if s.as_bytes().get(peer.end)==Some(&59)=>return Err(IdentityError::Mismatch),
        _=>{}
    }
    let payload=l..h;
    let check=frame(&s[payload.clone()]).map_err(|_|IdentityError::Authoritative)?;
    if check.as_slice()!=[0..payload.len()]{return Err(IdentityError::Mismatch);}
    Ok(Identity{canonical:peer,payload,separator:sep.map(|(a,_)|a)})
}
