use hashbrown::HashSet;
use index_vec::{IndexVec, index_vec};
use petgraph::{Direction, Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{
    ModScope, ProgramFnKey, typing::{
        tst::{ChildFnKey, ChildKind, Program, ProgramFnCall}, types::{Dim, ResolvedType, Scalar},
    }
};

index_vec::define_index_type! {
    pub struct ContractKey = u32;
}

// Indexed by samke key as `children`
// Values indexed by child's contract keys (have same length as child.contracts,
// Values values are keys for this struct's contracts struct
#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct ChildContractMap(pub IndexVec<ChildFnKey, IndexVec<ContractKey, ContractKey>>);
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PartialChildContractMap(pub IndexVec<ChildFnKey, Option<IndexVec<ContractKey, ContractKey>>>);

impl PartialChildContractMap {
    pub fn new(num_children: usize) -> Self {
        Self(index_vec![None; num_children])
    }

    pub fn init_child(&mut self, child: ChildFnKey, child_map: IndexVec<ContractKey, ContractKey>) {
        assert_eq!(self.0[child], None);
        self.0[child] = Some(child_map);
    }

    pub fn finalize(self) -> ChildContractMap {
        ChildContractMap(self.0.into_iter().map(|op| op.unwrap()).collect())
    }
}


#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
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

pub fn resolve_contracts(program: &mut Program, module: &ModScope) {
    let call_graph = CallGraph::new(&program);
    let resolution_order = call_graph.get_resolution_order();
    // TODO: Can use child_contract_map as resolved?
    let mut resolved = index_vec![false; program.functions.len()];
    let mut child_contract_map = index_vec![None; program.functions.len()];

    println!("{:?}", call_graph.graph);

    for func_key in resolution_order {
        println!("Resolving {:?}", func_key);
        assert!(!resolved[func_key]);

        let func = &mut program.functions[func_key];

        let args = (0..func.generics.len())
            .map(|i| Scalar::TyVar(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        let dims = (0..func.named_dims.len())
            .map(|i| Dim::Variable(i.try_into().unwrap()))
            .collect::<Vec<_>>();
        let contracts = func.contracts.clone();
        let child_contracts = PartialChildContractMap::new(func.children.len());

        let mut resolver = Resolver {
            program,
            module,
            resolved: &mut resolved,
            contracts,
            seen: HashSet::new(),
            child_contracts,
        };

        resolver.add_child_contracts(func_key, &args, &dims, 0);

        let Resolver { contracts, child_contracts, .. } = resolver;
        let func = &mut program.functions[func_key];
        func
            .contracts
            .extend(contracts);
        child_contract_map[func_key] = Some(child_contracts);

        resolved[func_key] = true;

        // TODO: find all callers of func and setup their child_contract_map entry for func
        let func = &program.functions[func_key]; // Reborrow immutable
        for caller_key in call_graph.get_callers(func_key) {
            if !resolved[caller_key] { continue }
            let caller_child_contract_map = child_contract_map[caller_key].as_mut().unwrap();

            let caller = &program.functions[caller_key];
            let caller_calls_me = caller.children.iter().filter_map(|child| if let &ChildKind::Program(cfk) = child { Some(cfk) } else { None }).filter(|&cfk| caller.callees[cfk].key == func_key);
            for cfk in caller_calls_me {
                let pfc = &caller.callees[cfk];
                let contract_map = func.contracts.iter().map(|my_contract| {
                    // TODO: Slow linear search... maybe contracts should be a hash map?
                    // Maybe Just during resolution?
                    // TODO: subst'ing every contract is really slow
                    let (caller_contract_key, _contract) = caller.contracts.iter_enumerated().find(|(_key, caller_contract)| {
                        let subst_contract = caller_contract.subst_ty_vars(&pfc.generics, &pfc.dims);
                        &subst_contract == my_contract
                    }).unwrap();
                    caller_contract_key
                }).collect();
                caller_child_contract_map.init_child(cfk, contract_map);
            }
        }

        println!("{:?}", child_contract_map);
    }

    for (func_key, op) in child_contract_map.into_iter_enumerated() {
        program.functions[func_key].children_contract_map = op.unwrap().finalize();
    }
}

struct CallGraph {
    graph: Graph<(), ()>,
    // By inserting the nodes in order, we guarantee that the PFKs and the NodeIds are equal
    // node_lookup: IndexVec<ProgramFnKey, NodeIndex>,
}

impl CallGraph {
    fn new(program: &Program) -> Self {
        let mut graph = Graph::new();
        for key in program.functions.indices() {
            let node_id = graph.add_node(());
            assert_eq!(usize::from(key), node_id.index());
        }

        for (my_key, func) in program.functions.iter_enumerated() {
            let my_key = NodeIndex::new(my_key.into());
            for child in &func.children {
                let child_node = match *child {
                    ChildKind::Builtin(_) | ChildKind::Contract(_) => continue,
                    ChildKind::Program(cfk) => NodeIndex::new(func.callees[cfk].key.into()),
                };
                graph.update_edge(my_key, child_node, ());
            }
        }

        CallGraph { graph }
    }

    fn get_resolution_order(&self) -> Vec<ProgramFnKey> {
        let topo_cycles = petgraph::algo::tarjan_scc(&self.graph);

        topo_cycles
            .into_iter()
            .flatten()
            .map(|node_index| node_index.index().into())
            .collect()
    }

    fn get_callers(&self, func: ProgramFnKey) -> impl Iterator<Item=ProgramFnKey> {
        self.graph.neighbors_directed(NodeIndex::new(func.into()), Direction::Incoming).map(|n| n.index().into())
    }
}

struct Resolver<'a, 'ast> {
    program: &'a Program,
    module: &'a ModScope<'ast>,
    resolved: &'a IndexVec<ProgramFnKey, bool>,
    contracts: IndexVec<ContractKey, Contract>,
    seen: HashSet<ProgramFnCall>,
    child_contracts: PartialChildContractMap,
}

const RESOLVER_DEPTH_LIMIT: usize = 20;

impl<'a, 'ast> Resolver<'a, 'ast> {
    fn add_child_contracts(
        &mut self,
        parent_func_key: ProgramFnKey,
        type_args: &[Scalar],
        dim_args: &[Dim],
        depth: usize,
    ) {
        assert!(depth < RESOLVER_DEPTH_LIMIT, "Resolver depth limit exceeded");

        for (child_key, child) in self.program.functions[parent_func_key].children.iter_enumerated() {
            match child {
                ChildKind::Builtin(_) => {}
                &ChildKind::Contract(contract_key) => {
                    let contract =
                        &self.program.functions[parent_func_key].contracts[contract_key];
                    self.contracts
                        .push(contract.subst_ty_vars(type_args, dim_args));
                }
                &ChildKind::Program(cfk) => {
                    let call = &self.program.functions[parent_func_key].callees[cfk];
                    // TODO: pfc contracts need to be substituted into the function's contracts
                    // Way back in constraints I need to record when contracts are fulfilled
                    //
                    // TODO: how to handle self recursion?
                    let subst_call = call.subst_ty_vars(type_args, dim_args);

                    if self.seen.contains(&subst_call) {
                        continue;
                    }

                    let child_func = &self.program.functions[subst_call.key];
                    let child_contract_map = child_func.contracts.iter().map(|contract| {
                        let my_contract_key = self.contracts
                            .push(contract.subst_ty_vars(&subst_call.generics, &subst_call.dims));
                        my_contract_key
                    }).collect();

                    if depth == 0 && self.resolved[subst_call.key] {
                        self.child_contracts.init_child(cfk, child_contract_map);
                    }

                    if !self.resolved[subst_call.key] {
                        self.seen.insert(subst_call.clone());
                        self.add_child_contracts(
                            subst_call.key,
                            &subst_call.generics,
                            &subst_call.dims,
                            depth + 1,
                        );
                    }
                }
            }
        }
    }
}
