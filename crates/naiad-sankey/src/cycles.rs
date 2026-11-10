// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/parser/cycles.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Cycles among a sankey's links, which d3-sankey cannot lay out: the groups of nodes that
//! reach each other (Tarjan's strongly connected components, iterative so a long chain cannot
//! overflow the stack), each with the first link, in row order, that lies on a cycle inside it.
//! Linear in nodes plus links.

/// The strongly connected component of each node, numbered from 0, and their count. `links`
/// are (from, to) node indexes.
fn components(node_count: usize, links: &[(usize, usize)]) -> (Vec<usize>, usize) {
    // Out-links per node in row order.
    let mut head = vec![0usize; node_count + 1];
    for &(from, _) in links {
        head[from + 1] += 1;
    }
    for v in 0..node_count {
        head[v + 1] += head[v];
    }
    let mut out = vec![0usize; links.len()];
    let mut fill = head[..node_count].to_vec();
    for (k, &(from, _)) in links.iter().enumerate() {
        out[fill[from]] = k;
        fill[from] += 1;
    }
    const UNSEEN: usize = usize::MAX;
    let mut index = vec![UNSEEN; node_count];
    let mut low = vec![0usize; node_count];
    let mut component = vec![UNSEEN; node_count];
    let mut on_stack = vec![false; node_count];
    let mut stack: Vec<usize> = Vec::new();
    // The DFS path: a node, and the next of its out-links to follow.
    let mut path: Vec<(usize, usize)> = Vec::new();
    let mut counter = 0;
    let mut count = 0;
    for root in 0..node_count {
        if index[root] != UNSEEN {
            continue;
        }
        index[root] = counter;
        low[root] = counter;
        counter += 1;
        stack.push(root);
        on_stack[root] = true;
        path.push((root, head[root]));
        while let Some(&(v, e)) = path.last() {
            if e < head[v + 1] {
                let w = links[out[e]].1;
                if let Some(top) = path.last_mut() {
                    top.1 = e + 1;
                }
                if index[w] == UNSEEN {
                    index[w] = counter;
                    low[w] = counter;
                    counter += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    path.push((w, head[w]));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            path.pop();
            // `v` is done: fold its low link into its parent's; close its component if it
            // roots one.
            if let Some(&(parent, _)) = path.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] != index[v] {
                continue;
            }
            while let Some(w) = stack.pop() {
                on_stack[w] = false;
                component[w] = count;
                if w == v {
                    break;
                }
            }
            count += 1;
        }
    }
    (component, count)
}

/// Each cycle's first link in row order, as indexes into `links`, in row order.
pub fn cycle_links(node_count: usize, links: &[(usize, usize)]) -> Vec<usize> {
    let (component, count) = components(node_count, links);
    // A link inside one component lies on a cycle (its target reaches its source).
    let mut first: Vec<Option<usize>> = vec![None; count];
    for (k, &(from, to)) in links.iter().enumerate() {
        let c = component[from];
        if c == component[to] && first[c].is_none() {
            first[c] = Some(k);
        }
    }
    let mut out: Vec<usize> = first.into_iter().flatten().collect();
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::cycle_links;

    #[test]
    fn finds_one_link_per_cycle() {
        assert_eq!(cycle_links(2, &[(0, 1)]), Vec::<usize>::new());
        assert_eq!(cycle_links(1, &[(0, 0)]), vec![0]);
        assert_eq!(cycle_links(3, &[(0, 1), (1, 2), (2, 1), (2, 0)]), vec![0]);
        assert_eq!(
            cycle_links(4, &[(0, 1), (1, 0), (2, 3), (3, 2)]),
            vec![0, 2]
        );
    }
}
