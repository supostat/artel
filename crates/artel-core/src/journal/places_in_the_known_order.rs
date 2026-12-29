use std::collections::HashMap;
use std::hash::Hash;

struct Link {
    found_at: usize,
    known_place: usize,
    previous: Option<usize>,
}

pub(super) fn places_in_the_known_order<Key: Eq + Hash>(
    known: &[Key],
    found: &[Option<Key>],
) -> Vec<Option<usize>> {
    let mut known_places: HashMap<&Key, Vec<usize>> = HashMap::new();
    for (place, key) in known.iter().enumerate() {
        known_places.entry(key).or_default().push(place);
    }
    let mut links: Vec<Link> = Vec::new();
    let mut best_ends: Vec<usize> = Vec::new();
    for (found_at, key) in found.iter().enumerate() {
        let Some(candidates) = key.as_ref().and_then(|key| known_places.get(key)) else {
            continue;
        };
        for &known_place in candidates.iter().rev() {
            let length_before =
                best_ends.partition_point(|&end| links[end].known_place < known_place);
            links.push(Link {
                found_at,
                known_place,
                previous: length_before
                    .checked_sub(1)
                    .map(|shorter| best_ends[shorter]),
            });
            match best_ends.get_mut(length_before) {
                Some(end) => *end = links.len() - 1,
                None => best_ends.push(links.len() - 1),
            }
        }
    }
    let mut places = vec![None; found.len()];
    let mut next = best_ends.last().copied();
    while let Some(link) = next.map(|link| &links[link]) {
        places[link.found_at] = Some(link.known_place);
        next = link.previous;
    }
    places
}
