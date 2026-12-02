//! Median-neighbor alignment and cross-axis compaction for ordered layers.
//! The four mirrored sweeps use the Brandes–Köpf outline, independently
//! implemented. Exact ELK conflict treatment and tie-breaks remain oracle work.
use std::collections::{BTreeMap, VecDeque};

pub(super) fn compact(
    layers: &[Vec<usize>], pred: &[Vec<(usize,u32)>], succ: &[Vec<(usize,u32)>],
    extent: &[f64], real: usize, gap: f64,
) -> Vec<f64> {
    let len=extent.len();
    let mut layouts=Vec::new();
    for reverse_rank in [false,true] {
        for reverse_cross in [false,true] {
            let scan: Vec<Vec<usize>>= layers.iter()
                .map(|band| if reverse_cross { band.iter().rev().copied().collect() } else { band.clone() })
                .collect();
            let mut index=vec![0;len];
            for band in &scan {
                for (i,&v) in band.iter().enumerate(){index[v]=i;}
            }
            let mut root:Vec<_>=(0..len).collect();
            for i in 1..scan.len() {
                let rank=if reverse_rank { scan.len()-i-1 } else { i };
                let neighbors=if reverse_rank { succ }else{ pred };
                let prev=if reverse_rank { rank+1 } else { rank-1 };
                // An inner dummy segment takes precedence over an alignment
                // that would cross it in the pair of adjacent layers.
                let inner:Vec<_>=scan[rank].iter().filter(|&&v|v>=real).flat_map(|&v|
                    neighbors[v].iter().filter(move |&&(u,_)|u>=real).map(move |&(u,_)|(u,v))).collect();
                let mut last=None;
                for &v in &scan[rank] {
                    let mut adjacent:Vec<_>=neighbors[v].iter().map(|&(u,_)|u).collect();
                    adjacent.sort_by_key(|&u|index[u]);
                    adjacent.dedup();
                    if adjacent.is_empty(){continue;}
                    let n=adjacent.len();
                    for u in [adjacent[(n-1)/2], adjacent[n/2]] {
                        let pi=index[u];
                        if last.is_some_and(|l|pi<=l) || scan[prev].get(pi)!=Some(&u) {continue;}
                        if inner.iter().any(|&(a,b)| (index[a]<pi && index[b]>index[v])
                            || (index[a]>pi && index[b]<index[v])) {continue;}
                        let a=find(&mut root,u);
                        let b=find(&mut root,v);
                        root[b]=a;
                        last=Some(pi);
                        break;
                    }
                }
            }
            if let Some(mut coords)=coordinates(&scan,&mut root,extent,gap) {
                if reverse_cross {for p in &mut coords{*p = -*p;}}
                let min=coords.iter().zip(extent).map(|(p,w)|p-w*0.5).fold(f64::INFINITY,f64::min);
                let max=coords.iter().zip(extent).map(|(p,w)|p+w*0.5).fold(f64::NEG_INFINITY,f64::max);
                layouts.push((coords,min,max,reverse_cross));
            }
        }
    }
    if layouts.is_empty() {
        // A malformed block constraint cannot overlap cards. Use the
        // locally unaligned layer stack; callers still get defined routes.
        let mut coordinates=vec![0.;len];
        for band in layers {
            let mut offset=0.;
            for &v in band { coordinates[v]=offset+extent[v]*0.5;offset+=extent[v]+gap; }
        }
        return coordinates
    }
    let narrowest=layouts.iter().min_by(|a,b|(a.2-a.1).total_cmp(&(b.2-b.1))).unwrap();
    let (reference_lo,reference_hi)=(narrowest.1,narrowest.2);
    let mut output:Vec<_>=(0..len).map(|i|{
        let mut xs:Vec<_>=layouts.iter().map(|(coords,lo,hi,reverse)|coords[i]+
            if *reverse {reference_hi-hi}else{reference_lo-lo}).collect();
        xs.sort_by(f64::total_cmp);
        (xs[(xs.len()-1)/2]+xs[xs.len()/2])*0.5
    }).collect();
    let lo=output.iter().zip(extent).map(|(p,w)|p-w*0.5).fold(f64::INFINITY,f64::min);
    for (p,w) in output.iter_mut().zip(extent){*p-=lo+0.5*w;}
    output
}

fn find(parent:&mut [usize],v:usize)->usize {
    let mut at=v;
    while parent[at]!=at{at=parent[at];}
    let mut current=v;
    while current!=at{let next=parent[current];parent[current]=at;current=next;}
    at
}

fn coordinates(scan:&[Vec<usize>],roots:&mut [usize],extent:&[f64],gap:f64)->Option<Vec<f64>> {
    let mut blocks:BTreeMap<(usize,usize),f64>=BTreeMap::new();
    for band in scan {
        for pair in band.windows(2) {
            let (a,b)=(find(roots,pair[0]),find(roots,pair[1]));
            if a==b{return None;}
            let sep=(extent[pair[0]]+extent[pair[1]])*0.5+gap;
            let weight=blocks.entry((a,b)).or_default();
            *weight=weight.max(sep);
        }
    }
    let mut outgoing=vec![Vec::new();roots.len()];
    let mut indegree=vec![0;roots.len()];
    for ((a,b),weight) in blocks {outgoing[a].push((b,weight));indegree[b]+=1;}
    let root_count=(0..roots.len()).filter(|&i|roots[i]==i).count();
    let mut q:VecDeque<_>=(0..roots.len()).filter(|&i|roots[i]==i&&indegree[i]==0).collect();
    let mut processed=0;
    let mut coords=vec![0.;roots.len()];
    while let Some(a)=q.pop_front() {
        processed+=1;
        for &(b,w) in &outgoing[a] {
            coords[b]=f64::max(coords[b],coords[a]+w);
            indegree[b]-=1;
            if indegree[b]==0{q.push_back(b);}
        }
    }
    (processed==root_count).then(||(0..roots.len()).map(|v|coords[find(roots,v)]).collect())
}
