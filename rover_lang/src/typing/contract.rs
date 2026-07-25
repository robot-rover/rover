use index_vec::{IndexVec, index_vec};
use petgraph::{Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{
    ProgramFnKey,
    typing::{
        tst::{FuncKind, Program},
        types::{Dim, ResolvedType, Scalar},
    },
};

index_vec::define_index_type! {
    pub struct ContractKey = u32;
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Contract {
    pub name: String,
    pub args: Vec<ResolvedType>,
    pub ret: ResolvedType,
}

impl Contract {
    fn subst_ty_vars(&self, type_args: &[Scalar], dim_args: &[Dim]) -> Self {
        let args = self
            .args
            .iter()
            .map(|ty| ty.subst_ty_vars(type_args, dim_args))
            .collect();
        let ret = self.ret.subst_ty_vars(type_args, dim_args);

        Contract {
            name: self.name.clone(),
            args,
            ret,
        }
    }
}

type Contracts = IndexVec<ContractKey, Contract>;

struct Resolver {
    resolved: IndexVec<ProgramFnKey, bool>,
}

pub fn resolve_contracts(program: &mut Program) {
    let resolution_order = get_resolution_order(program);
    let mut resolved = index_vec![false; program.functions.len()];

    for func_key in resolution_order {
        let args = (0..program.functions[func_key].generics.len())
            .map(|i| Scalar::TyVar(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        let dims = (0..program.functions[func_key].named_dims.len())
            .map(|i| Dim::Variable(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        add_child_contracts(func_key, func_key, program, &mut resolved, &args, &dims);
    }
}

fn get_resolution_order(program: &Program) -> Vec<ProgramFnKey> {
    let mut call_graph = Graph::<ProgramFnKey, ()>::new();
    let prog_func_map: IndexVec<ProgramFnKey, NodeIndex> = program
        .functions
        .indices()
        .map(|key| call_graph.add_node(key))
        .collect();

    for (my_key, func) in program.functions.iter_enumerated() {
        for child in &func.children {
            let child_node = match *child {
                FuncKind::Builtin(_) | FuncKind::Contract(_) => continue,
                FuncKind::Program { key, .. } => prog_func_map[key],
            };
            call_graph.add_edge(prog_func_map[my_key], child_node, ());
        }
    }

    let topo_cycles = petgraph::algo::tarjan_scc(&call_graph);

    topo_cycles
        .iter()
        .flatten()
        .map(|&node_index| call_graph[node_index])
        .collect()
}

fn add_child_contracts(
    resolving_func_key: ProgramFnKey,
    parent_func_key: ProgramFnKey,
    program: &mut Program,
    resolved: &mut IndexVec<ProgramFnKey, bool>,
    type_args: &[Scalar],
    dim_args: &[Dim],
) {
    assert!(!resolved[resolving_func_key]);
    let mut contracts_to_add = Vec::new();

    for child in &program.functions[parent_func_key].children {
        match child {
            FuncKind::Builtin(_) => {}
            FuncKind::Contract(contract_key) => {
                let contract = &program.functions[parent_func_key].contracts[*contract_key];
                contracts_to_add.push(contract.subst_ty_vars(type_args, dim_args));
            }
            FuncKind::Program {
                key,
                generics: _,
                dims: _,
            } => {
                let _child_func = &program.functions[*key];
            }
        }
    }

    program.functions[resolving_func_key]
        .contracts
        .extend(contracts_to_add);

    resolved[resolving_func_key] = true;
}
