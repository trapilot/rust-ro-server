pub use tracing::{debug, info, warn};
#[inline]
pub fn get_cell_index_of(x: u16, y: u16, x_size: u16) -> usize {
    (x as u32 + y as u32 * x_size as u32) as usize
}
// Coming from herculesWS
pub static MOVE_COST: u16 = 10;
pub static MOVE_DIAGONAL_COST: u16 = 14;

pub static DIR_NORTH: u8 = 1;
pub static DIR_WEST: u8 = 2;
pub static DIR_SOUTH: u8 = 4;
pub static DIR_EAST: u8 = 8;

#[derive(Copy, Clone, Debug)]
pub struct PathNode {
    pub id: u32,
    pub parent_id: u32,
    pub x: u16,
    pub y: u16,
    pub g_cost: u16,
    pub f_cost: u16, // g_cost + heuristic
    pub is_open: bool,
    pub is_diagonal: bool,
}

impl PathNode {
    pub fn set_parent_id(&mut self, parent_id: u32) {
        self.parent_id = parent_id;
    }

    pub fn set_g_cost(&mut self, g_cost: u16) {
        self.g_cost = g_cost;
    }

    pub fn set_f_cost(&mut self, f_cost: u16) {
        self.f_cost = f_cost;
    }

    pub fn set_is_open(&mut self, is_open: bool) {
        self.is_open = is_open;
    }
}

// Coming from herculesWS
#[inline]
fn client_side_heuristic(x0: u16, y0: u16, x1: u16, y1: u16) -> u16 {
    MOVE_COST * manhattan_distance(x0, y0, x1, y1)
}

#[inline]
pub fn manhattan_distance(x0: u16, y0: u16, x1: u16, y1: u16) -> u16 {
    i16::abs(x1 as i16 - x0 as i16) as u16 + i16::abs(y1 as i16 - y0 as i16) as u16
}

#[inline]
pub fn is_direction(allowed_dir: u8, direction: u8) -> bool {
    (allowed_dir & direction) == direction
}

#[inline]
fn node_id(x: u16, y: u16, x_size: u16) -> u32 {
    x as u32 + y as u32 * x_size as u32
}

fn is_cell_walkable(cells: &[u16], x: u16, y: u16, x_size: u16) -> bool {
    if cells.is_empty() {
        warn!("Cannot call is_cell_walkable as cells are not initialized, returning false");
        return false;
    }
    let index = get_cell_index_of(x, y, x_size);
    (cells.get(index).unwrap() & 0b0000_0000_0000_0001) == 0b0000_0000_0000_0001
}

/**
 * Client use a A* algorithm for path finding.
 */
pub fn path_search_client_side_algorithm(
    x_size: u16,
    y_size: u16,
    cells: &[u16],
    source_x: u16,
    source_y: u16,
    destination_x: u16,
    destination_y: u16,
) -> Vec<PathNode> {
    let max_x = x_size - 1;
    let max_y = y_size - 1;
    let start_node = PathNode {
        id: node_id(source_x, source_y, max_x),
        parent_id: node_id(source_x, source_y, max_x),
        x: source_x,
        y: source_y,
        g_cost: 0,
        f_cost: client_side_heuristic(source_x, source_y, destination_x, destination_y),
        is_open: true,
        is_diagonal: false,
    };
    let mut open_set = Vec::with_capacity(14 * 14);
    open_set.push(start_node);
    let mut discovered_nodes = Vec::with_capacity(14 * 14);
    discovered_nodes.push(start_node);
    let mut current_node = start_node;
    let mut i = 0;
    while !open_set.is_empty() {
        let open_set_iter = open_set.iter();
        let current: (usize, &PathNode) = open_set_iter
            .enumerate()
            .reduce(|(min_node_index, min_node), (cur_index, cur_node)| {
                if cur_node.f_cost < min_node.f_cost {
                    return (cur_index, cur_node);
                }
                (min_node_index, min_node)
            })
            .unwrap(); // current node is the node with minimum f_cost
        current_node = *current.1;
        let current_index = current.0;
        if current_node.x == destination_x && current_node.y == destination_y {
            // debug!("found destination");
            break;
        }
        if i > 100 {
            // debug!("Path finding stuck in infinite loop. Abort");
            return vec![];
        }
        // debug!("{:?}", open_set);
        // debug!("iteration: {} -> current_node({}) {},{}", i, current_index,
        // current_node.x, current_node.y);
        open_set.swap_remove(current_index);
        // debug!("{:?}", open_set);
        current_node.set_is_open(false);
        i += 1;
        let allowed_dirs = allowed_dirs(max_x, max_y, current_node.x, current_node.y);
        /*
        For all allowed neighbor cells
        */
        if is_direction(allowed_dirs, DIR_SOUTH | DIR_EAST) && is_cell_walkable(cells, current_node.x + 1, current_node.y - 1, x_size) {
            add_neighbor(
                current_node.x + 1,
                current_node.y - 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_DIAGONAL_COST,
                true,
            );
        }
        if is_direction(allowed_dirs, DIR_EAST) && is_cell_walkable(cells, current_node.x + 1, current_node.y, x_size) {
            add_neighbor(
                current_node.x + 1,
                current_node.y,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_COST,
                false,
            );
        }
        if is_direction(allowed_dirs, DIR_NORTH | DIR_EAST) && is_cell_walkable(cells, current_node.x + 1, current_node.y + 1, x_size) {
            add_neighbor(
                current_node.x + 1,
                current_node.y + 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_DIAGONAL_COST,
                true,
            );
        }
        if is_direction(allowed_dirs, DIR_NORTH) && is_cell_walkable(cells, current_node.x, current_node.y + 1, x_size) {
            add_neighbor(
                current_node.x,
                current_node.y + 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_COST,
                false,
            );
        }
        if is_direction(allowed_dirs, DIR_NORTH | DIR_WEST) && is_cell_walkable(cells, current_node.x - 1, current_node.y + 1, x_size) {
            add_neighbor(
                current_node.x - 1,
                current_node.y + 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_DIAGONAL_COST,
                true,
            );
        }
        if is_direction(allowed_dirs, DIR_WEST) && is_cell_walkable(cells, current_node.x - 1, current_node.y, x_size) {
            add_neighbor(
                current_node.x - 1,
                current_node.y,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_COST,
                false,
            );
        }
        if is_direction(allowed_dirs, DIR_SOUTH | DIR_WEST) && is_cell_walkable(cells, current_node.x - 1, current_node.y - 1, x_size) {
            add_neighbor(
                current_node.x - 1,
                current_node.y - 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_DIAGONAL_COST,
                true,
            );
        }
        if is_direction(allowed_dirs, DIR_SOUTH) && is_cell_walkable(cells, current_node.x, current_node.y - 1, x_size) {
            add_neighbor(
                current_node.x,
                current_node.y - 1,
                destination_x,
                destination_y,
                max_x,
                &mut open_set,
                &mut discovered_nodes,
                &current_node,
                MOVE_COST,
                false,
            );
        }
    }

    let mut final_path: Vec<PathNode> = Vec::with_capacity(14 * 2);
    while current_node.id != current_node.parent_id {
        final_path.push(current_node);
        let current_node_option = discovered_nodes.iter().find(|node| node.id == current_node.parent_id);
        if current_node_option.is_none() {
            debug!("current_node_option.is_none()");
            break;
        }
        current_node = *current_node_option.unwrap();
    }
    final_path.reverse();
    final_path
}

pub fn allowed_dirs(max_x: u16, max_y: u16, x: u16, y: u16) -> u8 {
    let mut allowed_dirs: u8 = 0;
    if y < max_y {
        allowed_dirs |= DIR_NORTH;
    }
    if y > 0 {
        allowed_dirs |= DIR_SOUTH;
    }
    if x < max_x {
        allowed_dirs |= DIR_EAST;
    }
    if x > 0 {
        allowed_dirs |= DIR_WEST;
    }
    allowed_dirs
}

#[allow(clippy::too_many_arguments)]
fn add_neighbor(
    x: u16,
    y: u16,
    destination_x: u16,
    destination_y: u16,
    max_x: u16,
    open_set: &mut Vec<PathNode>,
    discovered_nodes: &mut Vec<PathNode>,
    current_node: &PathNode,
    move_cost: u16,
    is_diagonal: bool,
) {
    let neighbor_option = discovered_nodes.iter().find(|node| node.x == x && node.y == y);
    let tentative_gcost = current_node.g_cost + move_cost;
    let h_cost = client_side_heuristic(x, y, destination_x, destination_y);
    let neighbor: PathNode;
    if let Some(neighbor) = neighbor_option {
        let mut neighbor = *neighbor;
        if tentative_gcost < neighbor.g_cost {
            neighbor.set_parent_id(current_node.id);
            neighbor.set_g_cost(tentative_gcost);
            neighbor.set_f_cost(tentative_gcost + h_cost);
            if !neighbor.is_open {
                open_set.push(neighbor);
            }
            neighbor.set_is_open(true);
        }
    } else {
        // debug!("neighbor: {},{}", x, y);
        neighbor = PathNode {
            id: node_id(x, y, max_x),
            parent_id: current_node.id,
            x,
            y,
            g_cost: tentative_gcost,
            f_cost: tentative_gcost + h_cost,
            is_open: true,
            is_diagonal,
        };
        open_set.push(neighbor);
        discovered_nodes.push(neighbor);
    }
}

pub fn reach_cell_distance(dx: i32, dy: i32) -> i32 {
    (((dx * dx + dy * dy) as f64).sqrt() - 0.1).max(0.0) as i32
}

pub fn in_attack_range(px: i32, py: i32, tx: i32, ty: i32, range: i32) -> bool {
    reach_cell_distance(px - tx, py - ty) <= range.max(0)
}

pub fn truncate_path_to_range(mut path: Vec<PathNode>, target_x: u16, target_y: u16, range: i32) -> Vec<PathNode> {
    let first_in_range = path
        .iter()
        .position(|node| in_attack_range(node.x as i32, node.y as i32, target_x as i32, target_y as i32, range));
    if let Some(index) = first_in_range {
        path.truncate(index + 1);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(x: u16, y: u16) -> PathNode {
        PathNode {
            id: 0,
            parent_id: 0,
            x,
            y,
            g_cost: 0,
            f_cost: 0,
            is_open: false,
            is_diagonal: false,
        }
    }

    fn coords(path: &[PathNode]) -> Vec<(u16, u16)> {
        path.iter().map(|n| (n.x, n.y)).collect()
    }

    #[test]
    fn reach_cell_distance_matches_client_formula() {
        let cases = [
            (0, 0, 0),
            (1, 0, 0),
            (1, 1, 1),
            (2, 0, 1),
            (2, 1, 2),
            (3, 4, 4),
            (6, 6, 8),
            (-6, -6, 8),
        ];
        for (dx, dy, expected) in cases {
            assert_eq!(reach_cell_distance(dx, dy), expected, "dx={dx} dy={dy}");
        }
    }

    #[test]
    fn in_attack_range_cases() {
        assert!(in_attack_range(0, 0, 1, 1, 1));
        assert!(!in_attack_range(0, 0, 2, 1, 1));
        assert!(in_attack_range(0, 0, 6, 6, 9));
        assert!(in_attack_range(0, 0, 0, 0, -1));
    }

    #[test]
    fn truncate_path_stops_at_first_cell_in_range() {
        let path: Vec<PathNode> = (1..=10).map(|x| node(x, 0)).collect();
        let truncated = truncate_path_to_range(path, 10, 0, 1);
        assert_eq!(coords(&truncated).last(), Some(&(8, 0)));
        assert_eq!(truncated.len(), 8);
    }

    #[test]
    fn truncate_path_diagonal_long_range() {
        let path: Vec<PathNode> = (1..=10).map(|i| node(i, i)).collect();
        let truncated = truncate_path_to_range(path, 10, 10, 9);
        assert_eq!(coords(&truncated), vec![(1, 1), (2, 2), (3, 3)]);
    }

    #[test]
    fn truncate_path_edge_cases() {
        assert!(truncate_path_to_range(vec![], 5, 5, 1).is_empty());
        let path: Vec<PathNode> = (1..=3).map(|x| node(x, 0)).collect();
        let truncated = truncate_path_to_range(path, 20, 0, 1);
        assert_eq!(coords(&truncated), vec![(1, 0), (2, 0), (3, 0)]);
    }

    fn open_map(x_size: u16, y_size: u16) -> Vec<u16> {
        vec![1; x_size as usize * y_size as usize]
    }

    fn set_wall(cells: &mut [u16], x: u16, y: u16, x_size: u16) {
        cells[get_cell_index_of(x, y, x_size)] = 0;
    }

    fn legacy_walkable(cells: &[u16], x: u16, y: u16, x_size: u16) -> bool {
        if cells.is_empty() {
            return false;
        }
        (cells.get(get_cell_index_of(x, y, x_size)).unwrap() & 1) == 1
    }

    fn legacy_node_id(x: u16, y: u16, max_x: u16) -> u32 {
        x as u32 + y as u32 * max_x as u32
    }

    #[allow(clippy::too_many_arguments)]
    fn legacy_add_neighbor(
        x: u16,
        y: u16,
        destination: (u16, u16),
        max_x: u16,
        open_set: &mut Vec<PathNode>,
        discovered_nodes: &mut Vec<PathNode>,
        current_node: &PathNode,
        move_cost: u16,
        is_diagonal: bool,
    ) {
        let neighbor_option = discovered_nodes.iter().find(|node| node.x == x && node.y == y);
        let tentative_gcost = current_node.g_cost + move_cost;
        let h_cost = client_side_heuristic(x, y, destination.0, destination.1);
        if let Some(neighbor) = neighbor_option {
            let mut neighbor = *neighbor;
            if tentative_gcost < neighbor.g_cost {
                neighbor.set_parent_id(current_node.id);
                neighbor.set_g_cost(tentative_gcost);
                neighbor.set_f_cost(tentative_gcost + h_cost);
                if !neighbor.is_open {
                    open_set.push(neighbor);
                }
                neighbor.set_is_open(true);
            }
        } else {
            let neighbor = PathNode {
                id: legacy_node_id(x, y, max_x),
                parent_id: current_node.id,
                x,
                y,
                g_cost: tentative_gcost,
                f_cost: tentative_gcost + h_cost,
                is_open: true,
                is_diagonal,
            };
            open_set.push(neighbor);
            discovered_nodes.push(neighbor);
        }
    }

    fn legacy_path_search(
        x_size: u16,
        y_size: u16,
        cells: &[u16],
        source_x: u16,
        source_y: u16,
        destination_x: u16,
        destination_y: u16,
    ) -> Vec<PathNode> {
        let max_x = x_size - 1;
        let max_y = y_size - 1;
        let start_node = PathNode {
            id: legacy_node_id(source_x, source_y, max_x),
            parent_id: legacy_node_id(source_x, source_y, max_x),
            x: source_x,
            y: source_y,
            g_cost: 0,
            f_cost: client_side_heuristic(source_x, source_y, destination_x, destination_y),
            is_open: true,
            is_diagonal: false,
        };
        let mut open_set = vec![start_node];
        let mut discovered_nodes = vec![start_node];
        let mut current_node = start_node;
        let mut i = 0;
        let destination = (destination_x, destination_y);
        while !open_set.is_empty() {
            let (current_index, current) = open_set
                .iter()
                .enumerate()
                .reduce(|(min_index, min_node), (index, node)| {
                    if node.f_cost < min_node.f_cost {
                        return (index, node);
                    }
                    (min_index, min_node)
                })
                .unwrap();
            current_node = *current;
            if current_node.x == destination_x && current_node.y == destination_y {
                break;
            }
            if i > 100 {
                return vec![];
            }
            open_set.swap_remove(current_index);
            current_node.set_is_open(false);
            i += 1;
            let dirs = allowed_dirs(max_x, max_y, current_node.x, current_node.y);
            let (cx, cy) = (current_node.x, current_node.y);
            let candidates: [(u8, i32, i32, u16, bool); 8] = [
                (DIR_SOUTH | DIR_EAST, 1, -1, MOVE_DIAGONAL_COST, true),
                (DIR_EAST, 1, 0, MOVE_COST, false),
                (DIR_NORTH | DIR_EAST, 1, 1, MOVE_DIAGONAL_COST, true),
                (DIR_NORTH, 0, 1, MOVE_COST, false),
                (DIR_NORTH | DIR_WEST, -1, 1, MOVE_DIAGONAL_COST, true),
                (DIR_WEST, -1, 0, MOVE_COST, false),
                (DIR_SOUTH | DIR_WEST, -1, -1, MOVE_DIAGONAL_COST, true),
                (DIR_SOUTH, 0, -1, MOVE_COST, false),
            ];
            for (dir, dx, dy, cost, diagonal) in candidates {
                if !is_direction(dirs, dir) {
                    continue;
                }
                let nx = (cx as i32 + dx) as u16;
                let ny = (cy as i32 + dy) as u16;
                if legacy_walkable(cells, nx, ny, x_size) {
                    legacy_add_neighbor(
                        nx,
                        ny,
                        destination,
                        max_x,
                        &mut open_set,
                        &mut discovered_nodes,
                        &current_node,
                        cost,
                        diagonal,
                    );
                }
            }
        }
        let mut final_path = Vec::new();
        while current_node.id != current_node.parent_id {
            final_path.push(current_node);
            let Some(parent) = discovered_nodes.iter().find(|node| node.id == current_node.parent_id) else {
                break;
            };
            current_node = *parent;
        }
        final_path.reverse();
        final_path
    }

    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }
    }

    fn assert_adjacent_path(path: &[PathNode], source: (u16, u16), destination: (u16, u16)) {
        let steps = coords(path);
        assert!(!steps.is_empty(), "no path found");
        let mut previous = source;
        for &(x, y) in &steps {
            assert!(
                x.abs_diff(previous.0) <= 1 && y.abs_diff(previous.1) <= 1 && (x, y) != previous,
                "step {:?} is not adjacent to {:?}",
                (x, y),
                previous
            );
            previous = (x, y);
        }
        assert_eq!(steps.last(), Some(&destination));
    }

    #[test]
    fn node_ids_are_unique_across_row_end() {
        assert_ne!(node_id(299, 5, 300), node_id(0, 6, 300));
        let mut ids = std::collections::HashSet::new();
        for y in 0..5u16 {
            for x in 0..7u16 {
                assert!(ids.insert(node_id(x, y, 7)), "duplicate id at {x},{y}");
            }
        }

        let (x_size, y_size) = (300u16, 20u16);
        let cells = open_map(x_size, y_size);
        let path = path_search_client_side_algorithm(x_size, y_size, &cells, 297, 0, 299, 3);
        assert!(!path.is_empty());
        for step in &path {
            assert_eq!(
                step.id as usize,
                get_cell_index_of(step.x, step.y, x_size),
                "id of {},{}",
                step.x,
                step.y
            );
        }
    }

    #[test]
    fn path_search_rejects_degenerate_input() {
        assert!(path_search_client_side_algorithm(0, 0, &[], 0, 0, 0, 0).is_empty());
        assert!(path_search_client_side_algorithm(0, 5, &[], 0, 0, 1, 1).is_empty());
        assert!(path_search_client_side_algorithm(5, 0, &[], 0, 0, 1, 1).is_empty());
        let short_cells = open_map(10, 5);
        assert!(path_search_client_side_algorithm(10, 10, &short_cells, 0, 0, 9, 9).is_empty());
        let cells = open_map(10, 10);
        assert!(path_search_client_side_algorithm(10, 10, &cells, 20, 20, 5, 5).is_empty());
        assert!(path_search_client_side_algorithm(10, 10, &cells, 1, 1, 10, 3).is_empty());
        assert!(path_search_client_side_algorithm(10, 10, &cells, 1, 1, 3, 10).is_empty());
    }

    #[test]
    fn path_steps_are_adjacent_on_narrow_map() {
        let (x_size, y_size) = (3u16, 20u16);
        let mut cells = open_map(x_size, y_size);
        for y in 0..y_size {
            for x in 0..x_size {
                let open = match y {
                    0..=9 => x == 2,
                    10 => true,
                    _ => x == 0,
                };
                if !open {
                    set_wall(&mut cells, x, y, x_size);
                }
            }
        }
        let path = path_search_client_side_algorithm(x_size, y_size, &cells, 2, 0, 0, 19);
        assert_adjacent_path(&path, (2, 0), (0, 19));
    }

    #[test]
    fn path_search_matches_legacy_on_random_maps() {
        let (x_size, y_size) = (120u16, 120u16);
        let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
        let mut compared_non_empty = 0;
        for case in 0..3000 {
            let mut cells = open_map(x_size, y_size);
            for cell in cells.iter_mut() {
                if rng.below(100) < 25 {
                    *cell = 0;
                }
            }
            let pick_walkable = |rng: &mut XorShift| loop {
                let x = rng.below(x_size as u64) as u16;
                let y = rng.below(y_size as u64) as u16;
                if cells[get_cell_index_of(x, y, x_size)] & 1 == 1 {
                    return (x, y);
                }
            };
            let (sx, sy) = pick_walkable(&mut rng);
            let (dx, dy) = pick_walkable(&mut rng);

            let expected = legacy_path_search(x_size, y_size, &cells, sx, sy, dx, dy);
            let actual = path_search_client_side_algorithm(x_size, y_size, &cells, sx, sy, dx, dy);
            let shape = |path: &[PathNode]| {
                path.iter()
                    .map(|n| (n.x, n.y, n.g_cost, n.f_cost, n.is_diagonal))
                    .collect::<Vec<_>>()
            };
            assert_eq!(shape(&actual), shape(&expected), "case {case}: ({sx},{sy}) -> ({dx},{dy})");
            if !expected.is_empty() {
                compared_non_empty += 1;
            }
        }
        assert!(
            compared_non_empty > 300,
            "oracle comparison is too weak: {compared_non_empty} non-empty paths"
        );
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing only meaningful in release")]
    fn path_search_straight_95_under_budget() {
        let (x_size, y_size) = (300u16, 300u16);
        let cells = open_map(x_size, y_size);
        let runs = 2000u32;
        let started = std::time::Instant::now();
        for _ in 0..runs {
            let path = std::hint::black_box(path_search_client_side_algorithm(x_size, y_size, &cells, 100, 100, 195, 100));
            assert_eq!(path.len(), 95);
        }
        let average_micros = started.elapsed().as_secs_f64() * 1_000_000.0 / runs as f64;
        assert!(average_micros <= 30.0, "average {average_micros:.1} us per search");
    }
}
