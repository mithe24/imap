/// Trace predecessor links from the destination back to the start.
pub fn trace<T>(
    previous: &[Option<(usize, T)>],
    start: usize,
    end: usize,
) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut at = end;
    let mut remaining = previous.len();
    while remaining > 0 && at < previous.len() {
        path.push(at);
        if at == start {
            return Some(path);
        }
        let Some((before, _)) = &previous[at] else {
            return None;
        };
        at = *before;
        remaining -= 1;
    }
    None
}

#[cfg(kani)]
mod proofs {
    use super::trace;

    #[kani::proof]
    #[kani::unwind(5)]
    fn predecessor_trace_matches_reachability() {
        const MAX_NODES: usize = 4;
        let links: [Option<(usize, ())>; MAX_NODES] = kani::any();
        let len = usize::from(kani::any::<u8>());
        kani::assume(len <= MAX_NODES);
        let links = &links[..len];
        let start = kani::any();
        let end = kani::any();
        let actual = trace(links, start, end);

        let mut visited = [false; MAX_NODES];
        let mut expected = [0; MAX_NODES];
        let mut at = end;
        for i in 0..len {
            if at >= len || visited[at] {
                break;
            }
            visited[at] = true;
            expected[i] = at;
            if at == start {
                let Some(actual) = actual else {
                    panic!("reachable start must return a path");
                };
                assert!(actual.len() == i + 1);
                for j in 0..=i {
                    assert!(actual[j] == expected[j]);
                }
                return;
            }
            let Some((before, ())) = links[at] else {
                break;
            };
            at = before;
        }
        assert!(actual.is_none());
    }
}
