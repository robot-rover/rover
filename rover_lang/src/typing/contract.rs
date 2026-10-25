use hashbrown::HashSet;
use index_vec::{IndexVec, index_vec};
use petgraph::{Direction, Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{
    ModScope, ProgramFnKey,
    typing::{
        constraints::solve_call,
        functions::{CallKind, ModuleFnKind},
        scope::{TypeEnvironment, TypeScope},
        tst::{Child, ChildFnKey, Program, ProgramFnCall},
        types::{Dim, ResolvedType, Scalar},
    },
    unique_index_vec::UniqueIndexVec,
};

index_vec::define_index_type! {
    pub struct ContractKey = u32;
}
index_vec::define_index_type! {
    pub struct ResolvedContractKey = u32;
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
enum ParentContractKey {
    Inherited(ContractKey),
    Resolved(ResolvedContractKey),
}

// Indexed by same key as `callees`
// Values indexed by child's contract keys (have same length as child.contracts,
#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct ChildContractMap(pub IndexVec<ChildFnKey, IndexVec<ContractKey, Child>>);
#[derive(Debug, Serialize, Deserialize, Clone)]
struct PartialChildContractMap(
    pub IndexVec<ChildFnKey, Option<IndexVec<ContractKey, ParentContractKey>>>,
);

impl PartialChildContractMap {
    pub fn new(num_children: usize) -> Self {
        Self(index_vec![None; num_children])
    }

    fn init_child(
        &mut self,
        child: ChildFnKey,
        child_map: IndexVec<ContractKey, ParentContractKey>,
    ) {
        assert_eq!(self.0[child], None);
        self.0[child] = Some(child_map);
    }

    pub fn finalize(
        self,
        resolved_contracts: &IndexVec<ResolvedContractKey, Child>,
    ) -> ChildContractMap {
        ChildContractMap(
            self.0
                .into_iter()
                .map(|op| {
                    op.unwrap()
                        .into_iter()
                        .map(|pck| match pck {
                            ParentContractKey::Inherited(contract_key) => {
                                Child::Contract(contract_key)
                            }
                            ParentContractKey::Resolved(resolved_contract_key) => {
                                resolved_contracts[resolved_contract_key]
                            }
                        })
                        .collect()
                })
                .collect(),
        )
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    fn is_generic(&self) -> bool {
        let args_is_generic = self.args.iter().any(ResolvedType::is_generic);
        args_is_generic || self.ret.is_generic()
    }
}

pub fn resolve_contracts(program: &mut Program, module: &ModScope) {
    let call_graph = CallGraph::new(&program);
    let resolution_order = call_graph.get_resolution_order();
    // TODO: Can use child_contract_map as resolved?
    let mut resolved = index_vec![false; program.functions.len()];
    let mut child_contract_map = index_vec![None; program.functions.len()];
    let mut resolved_contracts_map = index_vec![None; program.functions.len()];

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
        let num_callees = func.callees.len();

        let mut resolver = Resolver::new(program, &mut resolved, contracts, num_callees);

        resolver.add_child_contracts(func_key, &args, &dims, 0);

        let Resolver {
            contracts,
            resolved_contracts,
            child_contracts,
            ..
        } = resolver;
        let func = &mut program.functions[func_key];
        func.contracts = contracts.finish();
        // TODO: assert None
        child_contract_map[func_key] = Some(child_contracts);
        resolved_contracts_map[func_key] = Some(resolved_contracts);

        resolved[func_key] = true;

        // Find all resolved callers of func and setup their child_contract_map entry for func
        let func = &program.functions[func_key]; // Reborrow immutable
        for caller_key in call_graph.get_callers(func_key) {
            if !resolved[caller_key] {
                continue;
            }
            let caller_child_contract_map = child_contract_map[caller_key].as_mut().unwrap();

            let caller = &program.functions[caller_key];
            let caller_calls_me = caller
                .callees
                .iter_enumerated()
                .filter(|&(_key, pfk)| pfk.key == func_key);
            for (cfk, _pfc) in caller_calls_me {
                let contract_map = func
                    .contracts
                    .iter()
                    .map(|_my_contract| {
                        // TODO: Slow linear search... maybe contracts should be a hash map?
                        // Maybe Just during resolution?
                        // TODO: subst'ing every contract is really slow
                        // let (caller_contract_key, _contract) = caller.contracts.iter_enumerated().find(|(_key, caller_contract)| {
                        //     let subst_contract = caller_contract.subst_ty_vars(&pfc.generics, &pfc.dims);
                        //     &subst_contract == my_contract
                        // }).unwrap();
                        // caller_contract_key
                        // TODO: need to check resolved_contracts and contracts!
                        todo!()
                    })
                    .collect();
                caller_child_contract_map.init_child(cfk, contract_map);
            }
        }
    }

    for ((func_key, op), resolved_contracts) in child_contract_map
        .into_iter_enumerated()
        .zip(resolved_contracts_map)
    {
        let mut pccm = op.unwrap();
        let resolved_contracts = resolved_contracts
            .unwrap()
            .finish()
            .into_iter()
            .map(|contract| {
                // TODO: this shouldn't be needed
                let mut ty_env = TypeEnvironment::default();
                let mut ty_scope = ty_env.as_scope();
                let args_ty = contract
                    .args
                    .iter()
                    .map(|arg| ty_scope.resolved_key(arg))
                    .collect();
                let ret_ty = ty_scope.resolved_key(&contract.ret);
                let resolved_call = solve_call(module, ty_scope, &contract.name, &args_ty, &ret_ty);
                let ty_scope = ty_env.as_scope(); // reborrow
                match resolved_call {
                    Ok(CallKind::ModuleFn {
                        key,
                        generics,
                        dims,
                        vec_dims,
                    }) => match module.functions[key].0 {
                        ModuleFnKind::Builtin(builtin) => Child::Builtin(builtin, vec_dims),
                        ModuleFnKind::ProgramFn(key) => {
                            // TODO: it should be fine for the resolution function to have contracts
                            // as long as they can be immediately resolved here
                            assert!(program.functions[key].contracts.is_empty());
                            let generics = generics
                                .into_iter()
                                .map(|sk| ty_scope.vals.context.scalar.probe_value(sk))
                                .collect();
                            let dims = dims
                                .into_iter()
                                .map(|dk| ty_scope.vals.context.dim.probe_value(dk))
                                .collect();
                            let cfk = program.functions[func_key].callees.push(ProgramFnCall {
                                key,
                                generics,
                                dims,
                            });
                            // Add an entry for the resolver
                            pccm.0.push(Some(IndexVec::new()));
                            Child::Program(cfk, vec_dims)
                        }
                    },
                    Ok(CallKind::Contract(_)) => unreachable!(),
                    Err(()) => todo!(),
                }
            })
            .collect();
        program.functions[func_key].children_contract_map = pccm.finalize(&resolved_contracts);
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
            for child in &func.callees {
                let child_node = NodeIndex::new(child.key.into());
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

    fn get_callers(&self, func: ProgramFnKey) -> impl Iterator<Item = ProgramFnKey> {
        self.graph
            .neighbors_directed(NodeIndex::new(func.into()), Direction::Incoming)
            .map(|n| n.index().into())
    }
}

struct Resolver<'a> {
    program: &'a Program,
    resolved: &'a IndexVec<ProgramFnKey, bool>,
    // TODO: Avoid cloning contracts
    contracts: UniqueIndexVec<ContractKey, Contract>,
    resolved_contracts: UniqueIndexVec<ResolvedContractKey, Contract>,
    seen: HashSet<ProgramFnCall>,
    child_contracts: PartialChildContractMap,
}

const RESOLVER_DEPTH_LIMIT: usize = 20;

impl<'a> Resolver<'a> {
    fn append_contract(&mut self, contract: Contract) -> ParentContractKey {
        if contract.is_generic() {
            ParentContractKey::Inherited(self.contracts.insert(contract))
        } else {
            ParentContractKey::Resolved(self.resolved_contracts.insert(contract))
        }
    }

    fn add_child_contracts(
        &mut self,
        parent_func_key: ProgramFnKey,
        type_args: &[Scalar],
        dim_args: &[Dim],
        depth: usize,
    ) {
        assert!(
            depth < RESOLVER_DEPTH_LIMIT,
            "Resolver depth limit exceeded"
        );

        let parent_func = &self.program.functions[parent_func_key];

        for (child_key, call) in parent_func.callees.iter_enumerated() {
            // TODO: pfc contracts need to be substituted into the function's contracts
            // Way back in constraints I need to record when contracts are fulfilled
            //
            // TODO: how to handle self recursion?
            let subst_call = call.subst_ty_vars(type_args, dim_args);

            if self.seen.contains(&subst_call) {
                continue;
            }

            let child_func = &self.program.functions[subst_call.key];
            let child_contract_map = child_func
                .contracts
                .iter()
                .map(|contract| {
                    let my_contract =
                        contract.subst_ty_vars(&subst_call.generics, &subst_call.dims);
                    self.append_contract(my_contract)
                })
                .collect();

            if depth == 0 && self.resolved[subst_call.key] {
                self.child_contracts
                    .init_child(child_key, child_contract_map);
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

    fn new(
        program: &'a mut Program,
        resolved: &'a mut IndexVec<ProgramFnKey, bool>,
        initial_contracts: IndexVec<ContractKey, Contract>,
        num_callees: usize,
    ) -> Self {
        let mut result = Self {
            program,
            resolved,
            resolved_contracts: UniqueIndexVec::new(),
            contracts: UniqueIndexVec::new(),
            seen: HashSet::new(),
            child_contracts: PartialChildContractMap::new(num_callees),
        };
        for contract in initial_contracts {
            result.append_contract(contract);
        }

        result
    }
}
