use hashbrown::HashSet;
use index_vec::{IndexSlice, IndexVec, index_vec};
use itertools::Itertools;
use petgraph::{Direction, Graph, graph::NodeIndex};
use serde::{Deserialize, Serialize};

use crate::{
    ModScope, TypingError, error::Span, indices::{ChildFnKey, ContractKey, DimVarKey, ProgramFnKey, ResolvedContractKey}, parser::ast::Ident, tst::FuncDef, typing::{
        constraints::{CallConstraint, solve_call},
        functions::{CallKind, ModuleFnKind},
        scope::{TypeEnvironment, TypeScope},
        tst::{Child, Program, ProgramFnCall},
        types::{Dim, ResolvedType, Scalar},
    }, unique_index_vec::{UniqueIndexMap, UniqueIndexVec},
};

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

#[derive(Debug, Serialize, Deserialize, Clone)]
struct PartialChildContractMapWithResolved {
    pub map: PartialChildContractMap,
    pub to_resolve: UniqueIndexMap<ResolvedContractKey, Contract, Span>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
pub struct Contract {
    pub name: String,
    pub args: Vec<ResolvedType>,
    pub ret: ResolvedType,
    pub call_site: Span,
}

impl Contract {
    fn subst_ty_vars(&self, type_args: &[Scalar], dim_args: &IndexSlice<DimVarKey, [Dim]>) -> Self {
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
            call_site: self.call_site.clone(),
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
    let mut all_child_contract_maps = index_vec![None; program.functions.len()];

    println!("{:?}", call_graph.graph);

    for func_key in resolution_order {
        println!("Resolving {:?}", func_key);
        assert!(all_child_contract_maps[func_key].is_none());

        let func = &mut program.functions[func_key];

        let args = (0..func.generics.len())
            .map(|i| Scalar::TyVar(i.try_into().expect("Too many type variables")))
            .collect::<Vec<_>>();
        let dims = (0..func.named_dims.len())
            .map(|i| Dim::Variable(i.try_into().expect("Too many dim variables")))
            .collect::<IndexVec<_, _>>();
        let contracts = func.contracts.clone();

        let resolver = Resolver::new(program, &mut all_child_contract_maps, contracts);

        let (child_contracts, contracts) = resolver.resolve(func_key, &args, &dims);

        let func = &mut program.functions[func_key];
        func.contracts = contracts;
        assert!(
            all_child_contract_maps[func_key]
                .replace(child_contracts)
                .is_none()
        );

        // Find all resolved callers of func and setup their all_child_contract_maps entry for func
        let func = &program.functions[func_key]; // Reborrow immutable
        for caller_key in call_graph.get_callers(func_key) {
            let Some(caller_child_contract_map) = all_child_contract_maps[caller_key].as_mut()
            else {
                continue;
            };

            let caller = &program.functions[caller_key];
            let caller_calls_me = caller
                .callees
                .iter_enumerated()
                .filter(|&(_key, (pfk, _span))| pfk.key == func_key);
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
                assert!(
                    caller_child_contract_map.map.0[cfk]
                        .replace(contract_map)
                        .is_none()
                );
            }
        }
    }

    for (func_key, op) in all_child_contract_maps.into_iter_enumerated() {
        let mut pccm = op.expect("We initialized all_child_contract_maps in the previous loop");
        let (resolved_contracts, errors): (IndexVec<ResolvedContractKey, Child>, Vec<TypingError>) =
            pccm.to_resolve
                .finish()
                .into_iter()
                .map(|(contract, span)| {
                    find_resolver(
                        module,
                        contract,
                        &mut program.functions[func_key],
                        &mut pccm.map,
                        span,
                    )
                })
                .partition_result();

        if errors.is_empty() {
            let final_ccm = pccm
                .map
                .0
                .into_iter()
                .map(|op| {
                    op.expect("All children should be resovled now")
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
                .collect();
            program.functions[func_key].children_contract_map = ChildContractMap(final_ccm);
        } else {
            program.functions[func_key].errors.extend(errors);
        }
    }
}

fn find_resolver(
    module: &ModScope,
    contract: Contract,
    function: &mut FuncDef,
    pccm: &mut PartialChildContractMap,
    resolve_site: Span,
) -> Result<Child, TypingError> {
    // TODO: this shouldn't be needed
    let mut ty_env = TypeEnvironment::default();
    let mut ty_scope = ty_env.as_scope();
    let args_ty = contract
        .args
        .iter()
        .map(|arg| ty_scope.resolved_key(arg))
        .collect_vec();
    let ret_ty = ty_scope.resolved_key(&contract.ret);
    // Spans don't matter since the error is mapped out later
    let func = Ident {
        name: contract.name.clone(),
        span: 0..0,
    };
    let args_span = vec![0..0; args_ty.len()];
    let call_site = contract.call_site.clone();
    let call_constraint = CallConstraint {
        ret_span: call_site.clone(),
        func: &func,
        args_ty,
        args_span,
        ret_ty,
    };
    let resolved_call = solve_call(module, ty_scope, &call_constraint).map_err(|_| {
        TypingError::NoContractResolver {
            contract,
            resolve_site,
        }
    })?;
    let ty_scope = ty_env.as_scope(); // reborrow
    match resolved_call {
        Some(CallKind::ModuleFn {
            key,
            generics,
            dims,
            vec_dims,
        }) => match module.functions[key].0 {
            ModuleFnKind::Builtin(builtin) => Ok(Child::Builtin(builtin, vec_dims)),
            ModuleFnKind::ProgramFn(key) => {
                // TODO: it should be fine for the resolution function to have contracts
                // as long as they can be immediately resolved here
                if !function.contracts.is_empty() {
                    todo!("Logic for handling transitive contracts in resolvers");
                }
                let generics = generics
                    .into_iter()
                    .map(|sk| ty_scope.vals.context.scalar.probe_value(sk))
                    .collect();
                let dims = dims
                    .into_iter()
                    .map(|dk| ty_scope.vals.context.dim.probe_value(dk))
                    .collect();
                let cfk = function.callees.push((
                    ProgramFnCall {
                        key,
                        generics,
                        dims,
                    },
                    0..0,
                ));
                // Add an entry for the resolver
                pccm.0.push(Some(IndexVec::new()));
                Ok(Child::Program(cfk, vec_dims))
            }
        },
        Some(CallKind::Contract(_)) => {
            unreachable!("call_constraint is not generic, it is not contract-eligible")
        }
        None => {
            unreachable!("call_constraint is fully resolved, ambiguous calls shouldn't be possible")
        }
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
            for (child, _span) in &func.callees {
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

struct Resolver<'a, T> {
    program: &'a Program,
    resolved: &'a IndexVec<ProgramFnKey, Option<T>>,
    // TODO: Avoid cloning contracts
    contracts: UniqueIndexVec<ContractKey, Contract>,
    resolved_contracts: UniqueIndexMap<ResolvedContractKey, Contract, Span>,
    seen: HashSet<ProgramFnCall>,
}

const RESOLVER_DEPTH_LIMIT: usize = 20;

impl<'a, T> Resolver<'a, T> {
    // TODO: have a different function for depth 0???
    fn add_child_contracts(
        &mut self,
        parent_func_key: ProgramFnKey,
        type_args: &[Scalar],
        dim_args: &IndexSlice<DimVarKey, [Dim]>,
        depth: usize,
        call_site: Span,
    ) -> PartialChildContractMap {
        assert!(
            depth < RESOLVER_DEPTH_LIMIT,
            "Resolver depth limit exceeded"
        );

        let parent_func = &self.program.functions[parent_func_key];

        let ivec = parent_func
            .callees
            .iter()
            .map(|(call, span)| {
                // For top level calls, mark the source as the call site of the function.
                // For deper traverses, keep the same call site from the original function.
                let call_site = if depth == 0 {
                    span.clone()
                } else {
                    call_site.clone()
                };
                // TODO: pfc contracts need to be substituted into the function's contracts
                // Way back in constraints I need to record when contracts are fulfilled
                //
                // TODO: how to handle self recursion?
                let subst_call = call.subst_ty_vars(type_args, dim_args);

                if self.seen.contains(&subst_call) {
                    return None;
                }

                let child_func = &self.program.functions[subst_call.key];
                let child_contract_map = child_func
                    .contracts
                    .iter()
                    .map(|contract| {
                        let my_contract =
                            contract.subst_ty_vars(&subst_call.generics, &subst_call.dims);
                        if my_contract.is_generic() {
                            ParentContractKey::Inherited(self.contracts.insert(my_contract))
                        } else {
                            ParentContractKey::Resolved(
                                self.resolved_contracts
                                    .insert(my_contract, call_site.clone()),
                            )
                        }
                    })
                    .collect();

                if self.resolved[subst_call.key].is_some() {
                    Some(child_contract_map)
                } else {
                    self.seen.insert(subst_call.clone());
                    self.add_child_contracts(
                        subst_call.key,
                        &subst_call.generics,
                        &subst_call.dims,
                        depth + 1,
                        call_site,
                    );

                    None
                }
            })
            .collect();

        PartialChildContractMap(ivec)
    }

    fn new(
        program: &'a mut Program,
        resolved: &'a mut IndexVec<ProgramFnKey, Option<T>>,
        initial_contracts: IndexVec<ContractKey, Contract>,
    ) -> Self {
        let mut result = Self {
            program,
            resolved,
            resolved_contracts: UniqueIndexMap::new(),
            contracts: UniqueIndexVec::new(),
            seen: HashSet::new(),
        };
        for contract in initial_contracts {
            assert!(contract.is_generic());
            result.contracts.insert(contract);
        }

        result
    }

    fn resolve(
        mut self,
        parent_func_key: ProgramFnKey,
        type_args: &[Scalar],
        dim_args: &IndexSlice<DimVarKey, [Dim]>,
    ) -> (
        PartialChildContractMapWithResolved,
        IndexVec<ContractKey, Contract>,
    ) {
        let map = self.add_child_contracts(parent_func_key, type_args, dim_args, 0, 0..0);

        (
            PartialChildContractMapWithResolved {
                map,
                to_resolve: self.resolved_contracts,
            },
            self.contracts.finish(),
        )
    }
}
