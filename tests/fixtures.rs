// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() % bound as u64) as usize
        }
    }
}

fn allocate(rng: &mut Rng, total: usize, buckets: usize) -> Vec<usize> {
    if buckets == 0 {
        return Vec::new();
    }
    let weights: Vec<u64> = (0..buckets).map(|_| 1 + rng.next() % 5).collect();
    let sum: u64 = weights.iter().sum();
    let mut out = Vec::with_capacity(buckets);
    let mut assigned = 0usize;
    for (i, &weight) in weights.iter().enumerate() {
        let share = if i + 1 == buckets {
            total - assigned
        } else {
            ((total as u64 * weight / sum) as usize).min(total - assigned)
        };
        out.push(share);
        assigned += share;
    }
    out
}

pub fn synth_dag(commits: usize, branches: usize, seed: u64) -> (Vec<Vec<usize>>, Vec<usize>) {
    if commits == 0 {
        return (Vec::new(), Vec::new());
    }
    let branch_count = branches.max(1).min(commits);
    let max_side = (commits - 1) / 2;
    let side_count = (branch_count - 1).min(max_side);
    let extra = commits - 1 - 2 * side_count;
    let mut rng = Rng::new(seed);
    let (side_extra, main_extra) = if side_count == 0 {
        (0, extra)
    } else {
        let side_share = (extra as u64 * (30 + rng.range(31)) as u64 / 100) as usize;
        (side_share, extra - side_share)
    };
    let side_lengths: Vec<usize> = allocate(&mut rng, side_extra, side_count)
        .into_iter()
        .map(|extra| 1 + extra)
        .collect();
    let main_slots = 2 * side_count + 1;
    let main_alloc = allocate(&mut rng, main_extra, main_slots);

    let mut chrono: Vec<Vec<usize>> = Vec::with_capacity(commits);
    chrono.push(Vec::new());
    let mut main_head = 0usize;
    let mut side_tips = Vec::with_capacity(side_count);
    for i in 0..side_count {
        for _ in 0..main_alloc[2 * i] {
            let idx = chrono.len();
            chrono.push(vec![main_head]);
            main_head = idx;
        }
        let mut side_head = main_head;
        for _ in 0..side_lengths[i] {
            let idx = chrono.len();
            chrono.push(vec![side_head]);
            side_head = idx;
        }
        side_tips.push(side_head);
        for _ in 0..main_alloc[2 * i + 1] {
            let idx = chrono.len();
            chrono.push(vec![main_head]);
            main_head = idx;
        }
        let idx = chrono.len();
        chrono.push(vec![main_head, side_head]);
        main_head = idx;
    }
    for _ in 0..main_alloc[main_slots - 1] {
        let idx = chrono.len();
        chrono.push(vec![main_head]);
        main_head = idx;
    }
    debug_assert_eq!(chrono.len(), commits);

    let mut tips_chrono = Vec::with_capacity(branch_count);
    tips_chrono.push(main_head);
    tips_chrono.extend(side_tips);
    if tips_chrono.len() < branch_count {
        let mut used = vec![false; commits];
        for &tip in &tips_chrono {
            used[tip] = true;
        }
        for commit in (0..commits).rev() {
            if tips_chrono.len() == branch_count {
                break;
            }
            if !used[commit] {
                used[commit] = true;
                tips_chrono.push(commit);
            }
        }
    }

    let mut parents = vec![Vec::new(); commits];
    for (old, ps) in chrono.into_iter().enumerate() {
        let new = commits - 1 - old;
        parents[new] = ps.into_iter().map(|p| commits - 1 - p).collect();
    }
    let branch_tips = tips_chrono
        .into_iter()
        .map(|tip| commits - 1 - tip)
        .collect();
    (parents, branch_tips)
}

#[cfg(test)]
mod tests {
    use super::synth_dag;
    use std::collections::HashSet;

    fn assert_valid(parents: &[Vec<usize>], tips: &[usize]) {
        let n = parents.len();
        for (child, ps) in parents.iter().enumerate() {
            for &parent in ps {
                assert!(parent > child, "parent {parent} must be older than {child}");
                assert!(parent < n, "parent {parent} out of bounds for {n} commits");
            }
        }
        assert!(tips.iter().all(|&tip| tip < n), "tip out of bounds");
    }

    #[test]
    fn synth_dag_is_deterministic_by_seed() {
        assert_eq!(synth_dag(1_000, 8, 42), synth_dag(1_000, 8, 42));
        assert_ne!(synth_dag(1_000, 8, 42), synth_dag(1_000, 8, 43));
    }

    #[test]
    fn synth_dag_has_forks_merges_and_valid_tips() {
        let (parents, tips) = synth_dag(1_000, 8, 7);
        assert_eq!(parents.len(), 1_000);
        assert_eq!(tips.len(), 8);
        assert_eq!(tips[0], 0);
        assert_eq!(tips.iter().copied().collect::<HashSet<_>>().len(), 8);
        assert_valid(&parents, &tips);
        assert!(parents.iter().any(|ps| ps.len() > 1));
        assert!(parents.iter().any(|ps| ps.is_empty()));
        let mut child_count = vec![0usize; parents.len()];
        for ps in &parents {
            for &parent in ps {
                child_count[parent] += 1;
            }
        }
        assert!(child_count.iter().any(|&count| count > 1));
    }

    #[test]
    fn synth_dag_handles_small_inputs() {
        assert_eq!(synth_dag(0, 5, 1), (Vec::new(), Vec::new()));
        let (parents, tips) = synth_dag(1, 5, 1);
        assert_eq!(parents, vec![Vec::<usize>::new()]);
        assert_eq!(tips, vec![0]);
        for commits in 2..12 {
            for branches in 1..=commits {
                let (parents, tips) = synth_dag(commits, branches, 3);
                assert_eq!(parents.len(), commits);
                assert_eq!(tips.len(), branches);
                assert_valid(&parents, &tips);
            }
        }
    }
}
