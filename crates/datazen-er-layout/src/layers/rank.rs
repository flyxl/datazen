//! Rank a DAG by the weighted linear edge-span objective used by ELK's
//! network-simplex strategy. The optimizer here is a cut-based pivot
//! algorithm rather than ELK's feasible-tree implementation; ties differ.
use crate::{Arc, LayoutError};
use std::collections::VecDeque;

pub(super) fn minimize_weighted_span(count: usize, arcs: &[Arc]) -> Result<Vec<usize>, LayoutError> {
    let mut outgoing = vec![Vec::new(); count];
    let mut indegree = vec![0; count];
    let mut cost = vec![0i64; count];
    for &Arc{from,to,weight} in arcs {
        outgoing[from].push(to);
        indegree[to] += 1;
        cost[from] -= i64::from(weight);
        cost[to] += i64::from(weight);
    }
    let mut ready: VecDeque<_> = (0..count).filter(|&x| indegree[x]==0).collect();
    let mut ranks = vec![0;count];
    let mut seen=0;
    while let Some(i) = ready.pop_front() {
        seen+=1;
        for &v in &outgoing[i] {
            ranks[v] = ranks[v].max(ranks[i]+1);
            indegree[v]-=1;
            if indegree[v]==0 {ready.push_back(v);}
        }
    }
    if seen != count {return Err(LayoutError::RankLimit);}
    let cap=cost.iter().filter(|&&x| x<0).map(|x| -x).sum::<i64>();
    if cap==0 {return Ok(ranks);}
    // Any feasible rank improvement decomposes into monotone raises of
    // threshold subsets after a global translation. Thus there is no
    // improvement iff there is no negative-cost upper-closed tight cut.
    // Move that cut to the next tight inequality; each step strictly
    // lowers integral objective, but pathological inputs have a budget.
    for _ in 0..(4*count+16) {
        let source=count;let sink=count+1;
        let mut flow=Flow::new(count+2);
        for (v,&c) in cost.iter().enumerate() {
            if c<0 {flow.insert(source,v,-c);}
            if c>0 {flow.insert(v,sink,c);}
        }
        for edge in arcs {
            if ranks[edge.to]==ranks[edge.from]+1 {flow.insert(edge.from,edge.to,cap+1);}
        }
        if flow.maximize(source,sink)==cap {
            let base = *ranks.iter().min().unwrap_or(&0);
            ranks.iter_mut().for_each(|r| *r -= base);
            return Ok(ranks)
        }
        let set=flow.reachable(source);
        let delta=arcs.iter().filter(|e| set[e.from]&&!set[e.to])
            .map(|e| ranks[e.to]-ranks[e.from]-1).min().filter(|&d|d>0)
            .ok_or(LayoutError::RankLimit)?;
        for (i,r) in ranks.iter_mut().enumerate() {
            if set[i] { *r += delta; }
        }
    }
    Err(LayoutError::RankLimit)
}

#[derive(Clone, Copy)]
struct Residual { to:usize, back:usize, value:i64 }

struct Flow { links:Vec<Vec<Residual>> }
impl Flow {
    fn new(n:usize)->Self {Self{links:vec![Vec::new();n]}}
    fn insert(&mut self,u:usize,v:usize,value:i64) {
        let back=self.links[v].len();
        let fwd=self.links[u].len();
        self.links[u].push(Residual{to:v,back,value});
        self.links[v].push(Residual{to:u,back:fwd,value:0});
    }
    fn levels(&self,s:usize)->Vec<i16> {
        let mut level=vec![-1;self.links.len()];
        let mut queue=VecDeque::from([s]);
        level[s]=0;
        while let Some(u)=queue.pop_front() {
            for &Residual{to,value,..} in &self.links[u] {
                if value>0 && level[to]<0 {level[to]=level[u]+1;queue.push_back(to);}
            }
        }
        level
    }
    fn reachable(&self,s:usize)->Vec<bool> {self.levels(s).into_iter().map(|x|x>=0).collect()}
    fn push(&mut self,u:usize,t:usize,upper:i64,level:&[i16],edges:&mut [usize])->i64 {
        if u==t {return upper;}
        while edges[u]<self.links[u].len() {
            let i=edges[u];
            let arc=self.links[u][i];
            if arc.value>0 && level[arc.to]==level[u]+1 {
                let change=self.push(arc.to,t,upper.min(arc.value),level,edges);
                if change>0 {
                    self.links[u][i].value-=change;
                    self.links[arc.to][arc.back].value+=change;
                    return change;
                }
            }
            edges[u]+=1;
        }
        0
    }
    fn maximize(&mut self,s:usize,t:usize)->i64 {
        let mut count=0;
        loop {
            let level=self.levels(s);
            if level[t]<0 {return count;}
            let mut work=vec![0;level.len()];
            loop {
                let step=self.push(s,t,i64::MAX,&level,&mut work);
                if step==0 {break;}
                count+=step;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_an_unconstrained_source_to_reduce_total_span() {
        let e=|from,to,weight|Arc{from,to,weight};
        let arcs=[e(0,1,1),e(1,2,1),e(3,2,10)];
        assert_eq!(minimize_weighted_span(4,&arcs).unwrap(),[0,1,2,1]);
    }

    #[test]
    fn small_dags_match_brute_force_optimum() {
        // Every connected forward-edge subset on four canonical vertices.
        let pairs=[(0,1),(0,2),(0,3),(1,2),(1,3),(2,3)];
        for mask in 1..64 {
            let arcs:Vec<_>=pairs.into_iter().enumerate()
                .filter(|(i,_)|mask&(1<<i)!=0)
                .map(|(i,(from,to))|Arc{from,to,weight:1+(i%3) as u32}).collect();
            let span=|r:&[usize]| arcs.iter().map(|e|
                u64::from(e.weight)*(r[e.to]-r[e.from]) as u64).sum::<u64>();
            let result=minimize_weighted_span(4,&arcs).unwrap();
            let expected=(0..256).filter_map(|bits| {
                let rs=[bits&3,(bits>>2)&3,(bits>>4)&3,(bits>>6)&3];
                arcs.iter().all(|e|rs[e.from]<rs[e.to]).then(|| span(&rs))
            }).min().unwrap();
            assert_eq!(span(&result),expected,"mask {mask}, ranks {result:?}");
        }
    }
}
