use hashbrown::HashSet;
use index_vec::{IndexVec, index_vec};
use petgraph::{Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{
    ProgramFnKey,
    typing::{
        tst::{FuncKind, Program, ProgramFnCall},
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

pub fn resolve_contracts(program: &mut Program) {
    let resolution_order = get_resolution_order(program);
    let mut resolved = index_vec![false; program.functions.len()];

    for func_key in resolution_order {
        assert!(!resolved[func_key]);

        let args = (0..program.functions[func_key].generics.len())
            .map(|i| Scalar::TyVar(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        let dims = (0..program.functions[func_key].named_dims.len())
            .map(|i| Dim::Variable(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        let mut resolver = Resolver::new(&program, &resolved);
        resolver.add_child_contracts(func_key, &args, &dims);
        let contracts_to_add = resolver.contracts;
        program.functions[func_key]
            .contracts
            .extend(contracts_to_add);

        resolved[func_key] = true;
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
                FuncKind::Program(ProgramFnCall { key, .. }) => prog_func_map[key],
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

struct Resolver<'a> {
    program: &'a Program,
    resolved: &'a IndexVec<ProgramFnKey, bool>,
    contracts: Vec<Contract>,
    seen: HashSet<ProgramFnCall>,
}

impl<'a> Resolver<'a> {
    fn new(program: &'a Program, resolved: &'a IndexVec<ProgramFnKey, bool>) -> Self {
        Self {
            resolved,
            program,
            contracts: Vec::new(),
            seen: HashSet::new(),
        }
    }

    fn add_child_contracts(
        &mut self,
        parent_func_key: ProgramFnKey,
        type_args: &[Scalar],
        dim_args: &[Dim],
    ) {
        for child in &self.program.functions[parent_func_key].children {
            match child {
                FuncKind::Builtin(_) => {}
                FuncKind::Contract(contract_key) => {
                    let contract =
                        &self.program.functions[parent_func_key].contracts[*contract_key];
                    self.contracts
                        .push(contract.subst_ty_vars(type_args, dim_args));
                }
                FuncKind::Program(call) => {
                    let subst_call = call.subst_ty_vars(type_args, dim_args);

                    if self.seen.contains(&subst_call) {
                        continue;
                    }

                    let child_func = &self.program.functions[subst_call.key];
                    for contract in &child_func.contracts {
                        self.contracts
                            .push(contract.subst_ty_vars(&subst_call.generics, &subst_call.dims));
                    }

                    if !self.resolved[subst_call.key] {
                        self.seen.insert(subst_call.clone());
                        // Also, need to end cycles by keeping a set of all resolving fns
                        self.add_child_contracts(
                            subst_call.key,
                            &subst_call.generics,
                            &subst_call.dims,
                        );
                    }
                }
            }
        }
    }
}
