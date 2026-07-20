use enum_map::EnumMap;
use index_vec::{IndexVec, index_vec};
use petgraph::{Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{ProgramFnKey, typing::{functions::FuncType, tst::{FuncKind, Program}, types::{ResolvedType, Scalar}}};

index_vec::define_index_type! {
    pub struct ContractKey = u32;
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Contract {
    pub name: String,
    pub ty: FuncType<()>,
}

type Contracts = IndexVec<ContractKey, Contract>;

struct Resolver {
    resolved: IndexVec<ProgramFnKey, bool>,
}

pub fn resolve_contracts(program: &mut Program) {
    let resolution_order = get_resolution_order(program);
    let mut resolved = index_vec![false; program.functions.len()];

    for func_key in resolution_order {
        let args = (0..program.functions[func_key].generics.len()).map(|i| ResolvedType::scalar(Scalar::TyVar(i.try_into().unwrap()))).collect::<Vec<_>>();
        add_child_contracts(func_key, func_key, program, &mut resolved, &args);
    }
}

fn get_resolution_order(program: &Program) -> Vec<ProgramFnKey> {
    let mut call_graph = Graph::<FuncKind, ()>::new();
    let prog_func_map: IndexVec<ProgramFnKey, NodeIndex> = program.functions.indices().map(|pfk| {
        call_graph.add_node(FuncKind::Program(pfk))
    }).collect();
    let builtin_map = EnumMap::from_fn(|builtin| call_graph.add_node(FuncKind::Builtin(builtin)));

    for (my_key, func) in program.functions.iter_enumerated() {
        for child in &func.children {
            let child_node = match *child {
                FuncKind::Builtin(builtin) => builtin_map[builtin],
                FuncKind::Contract(_) => continue,
                FuncKind::Program(pfk) => prog_func_map[pfk],
            };
            call_graph.add_edge(prog_func_map[my_key], child_node, ());
        }
    }

    let topo_cycles = petgraph::algo::tarjan_scc(&call_graph);

    topo_cycles.iter().flatten().filter_map(|&node_index| {
        match call_graph[node_index] {
            FuncKind::Builtin(_)
            | FuncKind::Contract(_) => None,
            FuncKind::Program(program_fn_key) => Some(program_fn_key),
        }
    }).collect()
}

fn add_child_contracts(
    resolving_func_key: ProgramFnKey,
    parent_func_key: ProgramFnKey,
    program: &mut Program,
    resolved: &mut IndexVec<ProgramFnKey, bool>,
    type_args: &[ResolvedType],
) {
    assert!(!resolved[resolving_func_key]);
    for contract in &program.functions[parent_func_key].children {
    }
}
