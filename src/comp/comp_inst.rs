use std::collections::{BTreeMap, HashMap};

use crate::{
    cfg::RtlLimitCfg, hdl::ExprId,
    parser::{RifGenSrc, RifGenTop, get_rif, parser_expr::{ExprError, ExprValue, ParamValues}},
    rifgen::{
        Access, Address, AddressKind, AddressOffset, ClockingInfo, CounterInfo, DeclLine, DescIdx, Description, EMPTY_DESCRIPTION, EnumDef, EnumDefs, EnumKind,
        ExternalKind, Field, FieldHwKind, FieldPos, FieldSwKind, GenericRange, GenericValues, Interface, InterruptRegKind,
        InterruptSuffixes, InterruptTrigger, Limit, PasswordInfo, RegArrayKind, RegDef, RegDefOrIncl, RegIncludePath, RegInst, RegOverride, RegPulseKind, ResetVal, ResetValOverride, ResetValP,
        Rif, RifOutputs, RifPage, RifType, Rifmux, RifmuxGroup, RifmuxTop, SuffixInfo, SuffixTarget, SuffixTargets, Visibility, Width,
        order_dict::{OrderDict, OrderedDictIterV}
    }
};
use crate::hdl::{LogicExpr, SignalRange, PortList};
use crate::parser::parser_expr::{ExprTokens, Token};

use super::reg_impl::{HwRegs, RegImpl, RegImplDict};

#[derive(Clone, Debug)]
/// Instance of Rifmux
pub struct RifmuxInst {
    /// Type name
    pub type_name: String,
    /// Instance name
    pub inst_name: String,
    /// Address bus width
    pub addr_width: u8,
    /// Data bus width
    pub data_width: u8,
    /// Software interface clock definition
    pub sw_clocking: Vec<ClockingInfo>,
    /// Top description
    pub description: Description,
    /// Hardware Interface
    pub interface: Interface,
    /// List of component instance
    pub components: Vec<CompInst>,
    /// List of component group
    pub groups: Vec<RifmuxGroupInst>,
    /// Generic values
    pub generics: GenericValues,
    /// Optional top to instantiate rifmux and all referenced RIFs
    pub top: Option<RifmuxTop>,
}

#[derive(Clone, Debug)]
/// Instance of External Rif (i.e. basic memory space)
pub struct RifExt {
    pub inst_name: String,
    pub addr_width: u8,
    pub data_width: u8,
    pub description: Description,
}

#[derive(Clone, Debug)]
/// Component: Rifmux, Rif or External Rif
pub enum Comp {
    Rifmux(Box<RifmuxInst>),
    Rif(Box<RifInst>),
    External(Box<RifExt>),
}

impl Comp {
    pub fn is_rif(&self) -> bool {
        matches!(self, Comp::Rif(_))
    }

    pub fn is_rifmux(&self) -> bool {
        matches!(self, Comp::Rifmux(_))
    }

    pub fn is_external(&self) -> bool {
        matches!(self, Comp::External(_))
    }

    pub fn set_interface(&mut self, intf: &Interface) {
        match self {
            Comp::Rifmux(rifmux) => {
                for comp in rifmux.components.iter_mut() {
                    comp.inst.set_interface(intf);
                }
            },
            Comp::Rif(rif) => rif.interface = intf.clone(),
            Comp::External(_) => {},
        }
    }
}

#[derive(Clone, Debug)]
/// Component instance: a component with an address and an optional group name
pub struct CompInst {
    pub inst: Comp,
    pub addr: u64,
    pub group: String,
    pub optional: Option<LogicExpr>,
    /// Access to the component is gated by an input of the rifmux_en structure
    pub access_en: bool,
}

impl CompInst {
    /// Create a RifMux component
    pub fn new_mux(inst: RifmuxInst, addr: u64, group: &str, optional: Option<LogicExpr>) -> Self {
        CompInst {
            inst: Comp::Rifmux(inst.into()),
            addr,
            group: group.to_owned(),
            optional,
            access_en: false,
        }
    }

    /// Create a Rif component
    pub fn new_rif(inst: RifInst, addr: u64, group: &str, optional: Option<LogicExpr>) -> Self {
        CompInst {
            inst: Comp::Rif(inst.into()),
            addr,
            group: group.to_owned(),
            optional,
            access_en: false,
        }
    }

    /// Create an external component
    pub fn new_ext(inst: RifExt, addr: u64, group: &str, optional: Option<LogicExpr>) -> Self {
        CompInst {
            inst: Comp::External(inst.into()),
            addr,
            group: group.to_owned(),
            optional,
            access_en: false,
        }
    }

    pub fn get_name(&self) -> &str {
        self.inst.get_name()
    }

    pub fn get_type(&self) -> &str {
        self.inst.get_type()
    }

    pub fn get_addr_width(&self) -> u8 {
        self.inst.get_addr_width()
    }

    pub fn get_desc_short(&self, is_public: bool) -> String {
        self.inst.get_desc_short(is_public)
    }

    pub fn full_addr(&self, groups: &[RifmuxGroupInst]) -> u64 {
        let mut addr = self.addr;
        if !self.group.is_empty() {
            let group_offset = if let Some(group) = groups.iter().find(|x| x.name==self.group) {group.addr} else {0_u64};
            addr += group_offset;
        }
        addr
    }

    pub fn is_external(&self) -> bool {
        matches!(self.inst, Comp::External(_))
    }

    pub fn get_rif(&self) -> Option<&RifInst> {
        match &self.inst {
            Comp::Rif(rif) => Some(rif),
            _ => None
        }
    }

    pub fn get_rifmux(&self) -> Option<&RifmuxInst> {
        match &self.inst {
            Comp::Rifmux(rifmux) => Some(rifmux),
            _ => None
        }
    }

    /// Set if the access to the component is controlled by an input of the rifmux_en structure
    pub fn with_access_en(mut self, access_en: bool) -> Self {
        self.access_en = access_en;
        self
    }

    /// Check if the optional instance deifntion corresponds to an enable
    pub fn has_enable(&self) -> bool {
        self.optional.as_ref()
            .map(|o| o.is_id("rifs_en"))
            .unwrap_or(false)
    }

}

/// Helper struct to process an instance address when giving an offset and an AddressKind (Absolute/relative)
struct InstAddr{
    base: i64,
    incr: u64
}

impl InstAddr {

    /// Create InstAddr with default increment value
    /// Base is initialized to -incr to avoid edge effect at beginning
    pub fn new(incr: u8) -> Self {
        InstAddr{base: 0 - incr as i64, incr: incr as u64}
    }

    /// Update with new address
    pub fn updt(&mut self, addr: &Address, params: &ParamValues) -> u64 {
        let offset = addr.value(params);
        match addr.kind {
            AddressKind::Absolute => {
                self.base = offset as i64;
                self.base as u64
            }
            AddressKind::Relative => {
                offset.max(self.incr) + (self.base as u64)
            }
            AddressKind::RelativeSet => {
                self.base += offset.max(self.incr) as i64;
                self.base as u64
            }
        }
    }

    /// Increment address from base increment
    pub fn incr(&mut self) -> u64 {
        self.base += self.incr as i64;
        self.base as u64
    }

    /// Decrement address from base increment
    pub fn decr(&mut self) -> u64 {
        self.base -= self.incr as i64;
        self.base as u64
    }

    /// Return previous address
    pub fn base(&self) -> u64 {
        self.base as u64
    }
}

/// Group instances with a common offset under a common name prefix
#[derive(Clone, Debug)]
pub struct RifmuxGroupInst {
    /// Name of the RIF instance
    pub name: String,
    /// Base address of the group
    pub addr: u64,
    /// Description
    pub description: Description,
}

impl RifmuxGroupInst {

    pub fn new(name: String, addr: u64, description: Description) -> Self {
        RifmuxGroupInst { name, addr, description }
    }

    pub fn from(groups: &[RifmuxGroup], params: &ParamValues) -> Vec<Self> {
        let mut v = Vec::with_capacity(groups.len());
        let mut addr_inst = InstAddr::new(0);
        for g in groups.iter() {
            let addr = addr_inst.updt(&g.addr, params);
            v.push(RifmuxGroupInst::new(g.name.to_owned(), addr, g.description.clone()));
        }
        v
    }

}

#[derive(Clone, Debug)]
/// RIFs sources definition, parameter setting and dictionnary of partial fiels used to build RIF instance and implementation
pub struct RifsInfo<'a> {
    /// RIFs definition
    pub rifs: &'a HashMap<String, Rif>,
    /// Parameter values
    pub params: ParamValues,
    /// Generic values
    pub generics: GenericValues,
    /// Enum definition
    pub enums: EnumDefs,
    /// Partial field dictionnary: allows checking all part of a field are present at the end
    pub partials: PartialFieldDict,
    /// Suffixes used to name registers derived from interrupts
    pub intr_sfx: InterruptSuffixes,
}

impl<'a> RifsInfo<'a>  {
    pub fn new(rifs: &'a HashMap<String, Rif>, params: ParamValues, generics: GenericValues, enums: EnumDefs) -> Self {
        RifsInfo {
            rifs,
            params,
            generics,
            enums,
            partials: PartialFieldDict::new(),
            intr_sfx: InterruptSuffixes::default(),
        }
    }

    // Return reference to both parameter and generics
    pub fn param_gen(&self) -> (&ParamValues, &GenericValues) {
        (&self.params, &self.generics)
    }
}

/// Register Interface instance: collection of pages containing register, with clock/reset/interface type, ...
#[derive(Clone, Debug)]
pub struct RifInst {
    /// Instance name
    pub inst_name: String,
    /// Type name
    pub type_name: String,
    /// Address bus width
    pub addr_width: u8,
    /// Data bus width
    pub data_width: u8,
    /// Instance description
    pub description: Description,
    /// Type description
    pub base_description: Description,
    /// Enum definition
    pub enum_defs: EnumDefs,
    /// Register pages
    pub pages: Vec<RifPageInst>,
    /// Register structure definition (hardware implementation)
    pub reg_impl_defs: RegImplDict,
    /// List of register group instance
    pub hw_regs: HwRegs,
    /// List of all ports (clocks, resets, enable, clear, ...)
    pub ports: PortList,
    /// Software interface
    pub interface: Interface,
    /// Optional outputs
    pub outputs: RifOutputs,
    /// Suffix information
    pub suffix: Option<SuffixInfo>,
    /// Suffixes used to name registers derived from interrupts
    pub intr_sfx: InterruptSuffixes,
    /// Software interface clock definition
    pub sw_clocking: Vec<ClockingInfo>,
    /// Hardware interface clock definition
    pub hw_clocking: Vec<ClockingInfo>,
    /// Generic definition
    pub generics: GenericValues,
    /// Extra Custom information
    pub info: OrderDict<String,String>,
    /// Parameter values
    pub params: ParamValues,
}

impl RifInst {
    pub fn new(
        name: &str,
        rif: &Rif,
        top_params: &ParamValues,
        rifs: &HashMap<String, Rif>,
        description: Description,
        suffix: Option<SuffixInfo>,
        intr_sfx: &InterruptSuffixes,
    ) -> Result<Self, String> {
        let addr_incr = rif.data_width.nb_byte(); // Address align in byte
        // println!("[RifInst] Params in {} | Top={:?}, local={:?}",
        //     rif.name,
        //     top_params.items().collect::<Vec<_>>(),
        //     rif.parameters.items().collect::<Vec<_>>(),
        // );
        let mut params = top_params.clone();
        params.compile(rif.parameters.items())?;
        for k in top_params.keys().filter(|k| !rif.parameters.contains_key(*k)) {
            params.del_key(k);
        }
        // Build a list of all enum definition, checking potential included file
        let mut enum_defs : EnumDefs = rif.enum_defs.clone().into();
        for page in rif.pages.iter() {
            // Check for included rif and update the enum defs
            for inc in page.registers.iter().filter_map(RegDefOrIncl::get_inc) {
                let path = RegIncludePath::new(inc)?;
                let Some(inc_rif) = get_rif(rifs, path.rif) else {
                    return Err(format!("Unable to find {} in RIF definitions ({:?})", path.rif , rifs.keys()));
                };
                if inc_rif.data_width > rif.data_width {
                    return Err(format!("Included RIF {} uses larger register ({}) than {} ({}) !",
                        path.rif , inc_rif.data_width, rif.name, rif.data_width));
                }
                for e in &inc_rif.enum_defs {
                    // If the type name is documentation or defined in an external package
                    if e.name.contains(':') {
                        enum_defs.push(e.clone());
                    } else {
                        let mut enum_def = EnumDef::new(format!("{}_pkg::{}", inc_rif.name, e.name), e.description.clone());
                        enum_def.values = e.values.clone();
                        enum_defs.push(enum_def);
                    }
                }
            }
        }
        // Collect all register instantiated in a page
        let mut pages : Vec<RifPageInst> = Vec::with_capacity(rif.pages.len());
        let mut rifs_info = RifsInfo::new(rifs, params, rif.generics.clone(), enum_defs);
        rifs_info.intr_sfx = intr_sfx.clone();
        for page in rif.pages.iter() {
            // Create page instance
            let inst = RifPageInst::new(&mut rifs_info, page, addr_incr)?;
            pages.push(inst);
        }
        // Create the register implementation (for Hardware definition)
        let reg_impl_defs = RegImplDict::build(rif, &rifs_info)?;
        let hw_regs = HwRegs::build(&pages, &reg_impl_defs, &rifs_info)?;
        // Create hardware port list associated with the RIF instance
        let ports = PortList::new(rif, &pages, &reg_impl_defs, &hw_regs, &suffix);
        // Copy all relevant information in the RIF instance
        Ok(RifInst {
            inst_name: name.to_owned(),
            type_name: rif.name.to_owned(),
            addr_width: rif.addr_width,
            data_width: rif.data_width.value(),
            enum_defs: rifs_info.enums,
            description: if description.is_empty(false) {rif.description.clone()} else {description},
            base_description: rif.description.no_dollar(),
            pages,
            reg_impl_defs, hw_regs,
            ports,
            interface: rif.interface.clone(),
            outputs: rif.outputs,
            suffix,
            intr_sfx: intr_sfx.clone(),
            sw_clocking: rif.sw_clocking.clone(),
            hw_clocking: rif.hw_clocking.clone(),
            info: rif.info.clone(),
            generics: rif.generics.clone(),
            params: rifs_info.params
        })
    }

    /// Retrieve a hardware register implementation
    /// Suppose always exists except for coding error
    pub fn get_hw_reg(&self, name: &String) -> &RegImpl {
        self.reg_impl_defs.get(name)
            .unwrap_or_else(|| panic!("{name} should be defined in the hardware registers !"))
    }

    /// Retrieve an enum definition
    pub fn get_enum_def(&self, name: &str) -> Result<&EnumDef, String>{
        if let Some(ed) = self.enum_defs.find(name) {
            Ok(ed)
        } else {
            Err(format!("Unable to find enum {name}! Known enums are {:?}", self.enum_defs.list()))
        }
    }

    /// Type name with the optional suffix added when it is enabled for the target
    pub fn name_for(&self, target: SuffixTarget) -> String {
        match &self.suffix {
            Some(suffix) => suffix.apply(&self.type_name, target),
            None => self.type_name.clone(),
        }
    }

    /// Name with optional suffix: RTL package name when `is_pkg` is true, name used for software files otherwise.
    /// Generators should prefer [`RifInst::name_for`] to select precisely the target.
    pub fn name(&self, is_pkg: bool) -> String {
        self.name_for(if is_pkg {SuffixTarget::RtlPkg} else {SuffixTarget::Sw})
    }

    /// Iterate over all register instance accross all pages
    pub fn iter_reg(&self) -> impl Iterator<Item=&RifRegInst> {
        self.pages.iter()
            .filter(|p| p.external.is_none())
            .flat_map(|p| p.regs.iter())
    }

}

/// Page instance: collection of register at a given offset
#[derive(Clone, Debug)]
pub struct RifPageInst {
    /// Page Name
    pub name: String,
    /// List of register instances
    pub regs: Vec<RifRegInst>,
    /// Page address
    pub addr: u64,
    /// Width of the page when register implementation is external
    pub external: Option<u8>,
    /// Page description
    pub description: Description,
    /// List of address returning 0 when read (typically corresponding to disabled register)
    pub nulls: Vec<(u64,Access)>,
    /// Look-up table returning list of register index (regs) for a given register type
    reg_lut: OrderDict<String,Vec<usize>>
}

impl RifPageInst {
    pub fn new(
        rifs: &mut RifsInfo,
        page: &RifPage,
        addr_incr: u8,
    ) -> Result<Self, String> {
        let mut p = RifPageInst {
            name: page.name.to_owned(),
            addr: page.addr,
            description: page.description.clone(),
            regs: Vec::new(),
            nulls: Vec::new(),
            reg_lut: OrderDict::new(),
            external: if page.external {Some(page.addr_width)} else {None}
        };
        // Automatic instance: create one register from each definition
        // and check for any override in the instances vector
        if page.is_auto() {
            Self::reg_auto_inst(&mut p, rifs, page, addr_incr)?;
        }
        // Manual instance: create one register by instance
        // and retrieve all needed information from the definition
        else {
            let mut inst_addr = InstAddr::new(addr_incr);
            for reg in page.instances.iter() {
                // Check for optional register, check the addressL
                if let Some(ovr) = reg.reg_override.get(&None)
                    && !ovr.optional.is_empty()
                    && ovr.optional.eval_with_gen(&rifs.params,&rifs.generics)? == ExprValue::Value(0) {
                        // Add register disabled to the null list when address is absolute or relative with a given offset
                        // These disabled registers should typically not generate address error when accessed
                        let mut addr = reg.addr.value(&rifs.params);
                        if reg.addr.kind==AddressKind::Absolute || (reg.addr.kind == AddressKind::Relative && addr!=0) {
                            if reg.addr.kind==AddressKind::Relative {
                                addr = addr.wrapping_add(inst_addr.base());
                            }
                            let acc = ovr.optional_acc.unwrap_or(Access::NA);
                            p.nulls.push((addr, acc));
                        }
                        continue;
                }
                if let Some(regdef) = page.find_regdef_with(&reg.type_name, rifs.rifs, &rifs.intr_sfx) {
                    let addr = inst_addr.updt(&reg.addr, &rifs.params);
                    let range : Option<(String,GenericRange)>;
                    let nb : u16;
                    // Array declared by the definition: either folded into the fields `[N]`, or array of register instances `{N}`
                    let array_size_def = regdef.def.fold_array_size(&rifs.params)?;
                    let inst_size_def = regdef.def.inst_array_size(&rifs.params)?;
                    let array_size_inst = reg.array.eval_with_gen(&rifs.params, &rifs.generics)?;
                    if array_size_def > 1 || inst_size_def > 1 {
                        nb = array_size_def.max(inst_size_def) as u16;
                        range = None;
                        if array_size_inst.max() > 1 {
                            return Err(format!("Register array in both definition and instance not supported yet (Register {})", regdef.def.name));
                        }
                    } else {
                        nb = array_size_inst.max() as u16;
                        range = if let ExprValue::Range(n,r) = array_size_inst {Some((n,r))} else {None};
                    }
                    // println!("Register {} : def_array={} vs inst_array={array_size_inst:?} -> {nb}", regdef.def.name, regdef.def.array);
                    // For array create one instance per element with the array information
                    if nb > 1 {
                        inst_addr.decr(); // Pre-decrement because address will be incremented for each array element
                        for i in 0..nb {
                            let args =
                                if array_size_def > 1 {RegInstArgs::arr_def(i, nb)}
                                else {RegInstArgs::arr(i, nb, range.clone())};
                            p.add_reg(RifRegInst::new(regdef.def, inst_addr.incr(), Some(reg), args, regdef.incl.to_owned(), rifs)?);
                        }
                    }
                    // For non-array simply add the register with the optional interrupt information
                    else {
                        let args = RegInstArgs::Intr(regdef.intr_kind, regdef.intr_idx, false);
                        // Derived interrupt register (enable/mask/pending) inherit the field visibility of the base interrupt register
                        let inherited = if regdef.intr_kind.is_derived() {
                            page.find_intr_base_inst(&regdef, rifs.rifs, &rifs.intr_sfx).map(|base| reg.inherit_field_visibility(base))
                        } else {
                            None
                        };
                        p.add_reg(RifRegInst::new(regdef.def, addr, Some(inherited.as_ref().unwrap_or(reg)), args, regdef.incl, rifs)?);
                    }
                } else {
                    return Err(format!("Missing definition for {}", reg.type_name));
                }
            }
        }
        p.regs.sort_by_key(|r| r.addr);
        if !p.regs.is_empty() {
            let mut prev_reg = p.regs.first().expect("Page should not be empty !");
            // Create LUT regrouping register by type
            // And check for register overlap
            for (i,r) in p.regs.iter().enumerate() {
                if i > 0 && prev_reg.addr == r.addr {
                    if !prev_reg.sw_access.exclusive(r.sw_access) {
                        return Err(format!("[WARNING] Register {} overlapping with {} @ {}", r.reg_name, prev_reg.reg_name, r.addr));
                    } else {
                        // TODO: flag overlap somewhere so that it can handled properly in the generators
                    }
                }
                p.reg_lut.entry(&r.reg_type).push(i);
                prev_reg = r;
            }
        }
        Ok(p)
    }

    /// Create one instance of each register in the order of their declaration
    pub fn reg_auto_inst(&mut self, rifs: &mut RifsInfo, page: &RifPage, addr_incr: u8) -> Result<(), String> {
        let mut inst_addr = InstAddr::new(addr_incr);
        for r in page.registers.iter() {
            match r {
                RegDefOrIncl::Include(inc) => {
                    let path = RegIncludePath::new(inc)?;
                    let Some(rif) = get_rif(rifs.rifs, path.rif) else {
                        return Err(format!("Unable to find {} in RIF definitions ({:?})", path.rif , rifs.rifs.keys()));
                    };
                    let Some(inc_page) = rif.pages.iter().find(|x| x.name == path.page) else {
                        return Err(format!("Unable to find page {} in {})", path.page, path.rif));
                    };
                    //
                    if path.reg == "*" {
                        self.reg_auto_inst(rifs, inc_page, addr_incr)?;
                    } else {
                        return Err(format!("Single register include not supported yet : {inc}"));
                    }
                }
                RegDefOrIncl::Def(d) => {
                    if d.ignored(&rifs.params) {
                        continue;
                    }
                    // Look for override settings inside the page instance
                    let inst = page.find_reg_inst(&d.name);
                    // For interrupt register create one register instance per optional property (enable/mask/pending)
                    if !d.interrupt.is_empty() {
                        for (idx, info) in d.interrupt.iter().enumerate() {
                            // Note: address override for interrupt not supported yet
                            let _addr = inst_addr.incr();
                            self.add_reg(RifRegInst::new(d, _addr, inst, RegInstArgs::Intr(InterruptRegKind::Base, idx, true), None, rifs)?);
                            if info.enable.is_some() {
                                let _addr = inst_addr.incr();
                                let delta = if page.is_auto_legacy() && info.mask.is_some() {addr_incr} else {0} as u64;
                                self.add_reg(RifRegInst::new(d, _addr+delta, inst, RegInstArgs::Intr(InterruptRegKind::Enable, idx, true), None, rifs)?);
                            }
                            if info.mask.is_some() {
                                let _addr = inst_addr.incr();
                                let delta = if page.is_auto_legacy() && info.mask.is_some() {addr_incr} else {0} as u64;
                                self.add_reg(RifRegInst::new(d, _addr-delta, inst, RegInstArgs::Intr(InterruptRegKind::Mask, idx, true), None, rifs)?);
                            }
                            if info.pending {
                                let _addr = inst_addr.incr();
                                self.add_reg(RifRegInst::new(d, _addr, inst, RegInstArgs::Intr(InterruptRegKind::Pending, idx, true), None, rifs)?);
                            }
                        }
                    } else {
                        // Array folded into the fields `[N]` or array of register instances `{N}`
                        let nb_fold = d.fold_array_size(&rifs.params)? as u16;
                        let nb = nb_fold.max(d.inst_array_size(&rifs.params)? as u16);
                        if nb > 1 {
                            for i in 0..nb {
                                let addr_ovr = inst
                                    .and_then(|r| r.reg_override.get(&Some(i)) )
                                    .and_then(|ovr| ovr.addr.clone())
                                    .unwrap_or_default();
                                let _addr = inst_addr.updt(&addr_ovr, &rifs.params);
                                let args = if nb_fold > 1 {RegInstArgs::arr_def(i, nb)} else {RegInstArgs::arr(i, nb, None)};
                                self.add_reg(RifRegInst::new(d, _addr, inst, args, None, rifs)?);
                            }
                        } else {
                            let addr_updt = inst
                                .and_then(|r| r.reg_override.get(&None) )
                                .and_then(|ovr| ovr.addr.clone())
                                .unwrap_or_default();
                            let _addr = inst_addr.updt(&addr_updt, &rifs.params);
                            self.add_reg(RifRegInst::new(d, _addr, inst, RegInstArgs::Basic, None, rifs)?);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Convert a page from automatic instance to manual
    pub fn convert_to_manual(&self, page: &RifPage, rifs: &HashMap<String, Rif>) -> Result<Vec<RegInst>, String> {
        if !page.is_auto() {
            return Err(format!("Page '{}' is already using manual instancing", page.name));
        }
        if !page.instances.is_empty() {
            return Err(format!(
                "Page '{}' has {} per-register override(s) in its `instances:` block; converting a page with existing overrides is not supported yet",
                page.name, page.instances.len()
            ));
        }
        let mut instances = Vec::with_capacity(self.regs.len());
        for r in self.regs.iter() {
            if let Some(idx) = r.array.opt_idx() {
                // In an automatic page, an array always comes from the register definition: either `[N]` (Def) or `{N}` (Inst)
                // The array is then still declared by the definition, so only the first element is converted
                if !r.array.is_def() && !r.array.is_inst() {
                    return Err(format!(
                        "Register '{}' uses a generic-driven array; converting is not supported yet", r.reg_name
                    ));
                }
                if idx > 0 {
                    continue;
                }
            }
            if r.intr_info.0 == InterruptRegKind::Base && !r.intr_info.1.is_empty() {
                return Err(format!(
                    "Register '{}' uses a named secondary interrupt block (`alt`); converting is not supported yet", r.reg_name
                ));
            }
            let name = r.reg_name.clone();
            let mut reg_override = HashMap::new();
            // Derived interrupt registers are looked up with their definition name since their suffix is configurable
            let def_name = if r.intr_info.0.is_derived() {&r.reg_type} else {&r.reg_name};
            if let Some(regdef) = page.find_regdef(def_name, rifs)
                && !regdef.def.optional.is_empty() {
                let mut optional = ExprTokens::new(1);
                optional.push(Token::Var(regdef.def.optional.clone()));
                reg_override.insert(None, RegOverride {
                    optional,
                    optional_acc: Some(regdef.def.optional_acc),
                    ..Default::default()
                });
            }
            instances.push(RegInst {
                inst_name: name.clone(),
                type_name: name,
                group_name: String::new(),
                addr: Address::new(AddressKind::Absolute, AddressOffset::Value(r.addr)),
                array: ExprTokens::new(0),
                reg_override,
                src: DeclLine::default(),
            });
        }
        Ok(instances)
    }

    /// Add a new register instance
    pub fn add_reg(&mut self, inst: Option<RifRegInst>) {
        if let Some(inst) = inst {
            self.regs.push(inst);
        }
    }

    /// Iterator on register type
    pub fn iter_reg_type(&self) -> RegInstTypeIter<'_> {
        RegInstTypeIter {
            regs: &self.regs,
            lut_iter: self.reg_lut.values(),
        }
    }

    /// Iterator on all instances of a given type
    pub fn inst_by_type(&self, type_name: &str) -> RegTypeInstIter<'_> {
        RegTypeInstIter {
            regs: &self.regs,
            idx: self.reg_lut.get(type_name).map_or(&[], |x| x.as_slice()),
        }
    }

    /// True when page is external
    pub fn is_external(&self) -> bool {
        self.external.is_some()
    }
}

//-----------------------------------------------------------------------------
// Implement iterator on value only
pub struct RegInstTypeIter<'a> {
    regs: &'a Vec<RifRegInst>,
    lut_iter: OrderedDictIterV<'a,Vec<usize>>,
}

impl<'a> Iterator for RegInstTypeIter<'a> {
    type Item = &'a RifRegInst;

    fn next(&mut self) -> Option<Self::Item> {
        let v = self.lut_iter.next()?;
        Some(&self.regs[v[0]])
    }
}

pub struct RegTypeInstIter<'a> {
    regs: &'a Vec<RifRegInst>,
    idx: &'a [usize],
}

impl<'a> Iterator for RegTypeInstIter<'a> {
    type Item = &'a RifRegInst;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(&i) = self.idx.first() {
            self.idx = &self.idx[1..];
            self.regs.get(i)
        } else {
            None
        }
    }
}

//-----------------------------------------------------------------------------

/// Pair of u16 giving index over dimension
/// The enum variant allows to make the difference between an array at the register definition level or the instance level
#[derive(Clone, Debug)]
pub enum ArrayIdx{
    Def(u16,u16),
    Inst(u16,u16),
    Gen(u16,GenericRange,String),
}

impl ArrayIdx {

    /// Return array index
    pub fn idx(&self) -> u16 {
        match self {
            ArrayIdx::Def(idx, _) => *idx,
            ArrayIdx::Inst(idx, _) => *idx,
            ArrayIdx::Gen(idx, _, _) => *idx,
        }
    }

    /// Return max dimension of the array
    pub fn dim(&self) -> u16 {
        match self {
            ArrayIdx::Def(_, dim) => *dim,
            ArrayIdx::Inst(_, dim) => *dim,
            ArrayIdx::Gen(_, range,_) => range.max,
        }
    }

    /// Return array index only for "true" arrays
    pub fn opt_idx(&self) -> Option<u16> {
         if self.dim() > 0 {
            Some(self.idx())
        } else {
            None
        }
    }

    /// Display the dimension of the array as a string, with or without bracket
    // Could offer option to select the kind of bracket : none, straight bracket, parenthesis at least
    pub fn idx_str(&self, bracket: bool) -> String {
        if self.dim() > 0 {
            if bracket {
                format!("[{}]", self.idx())
            } else {
                format!("{}", self.idx())
            }
        } else {
            "".to_owned()
        }
    }

    /// Return the array dimension only if instance, otherwise return 0
    pub fn dim_inst(&self) -> u16 {
        if self.is_def() {0}
        else {self.dim()}
    }

    /// Return the array dimension only if definition, otherwise return 0
    pub fn dim_def(&self) -> u16 {
        if !self.is_def() {0}
        else {self.dim()}
    }

    pub fn is_def(&self) -> bool {
        matches!(self,ArrayIdx::Def(_,_))
    }

    pub fn is_inst(&self) -> bool {
        matches!(self,ArrayIdx::Inst(_,_))
    }

    pub fn gen_name(&self) -> Option<&str> {
        match self {
            ArrayIdx::Gen(_, _,name) => Some(name),
            _ => None,
        }
    }
}

impl std::fmt::Display for ArrayIdx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArrayIdx::Def(idx, dim) => write!(f, "{idx}/{dim} (Def)"),
            ArrayIdx::Inst(idx, dim) => write!(f, "{idx}/{dim} (Inst)"),
            ArrayIdx::Gen(idx, range, name) => write!(f, "{idx}/{} (Generic: {name})", range.max),
        }
    }
}

impl Default for ArrayIdx {
    fn default() -> Self {
        ArrayIdx::Def(0,0)
    }
}

/// Argument for register instance to distinguish some special cases such as interrupt and arrays
pub enum RegInstArgs {
    /// Basic single dimension register
    Basic,
    /// Interrupt register with variant (enable/mask/pending) with index of alternate name, and flag indicating if instance was automatic
    Intr(InterruptRegKind,usize,bool),
    /// Array register (either from definition or instance)
    Arr(ArrayIdx),
}

impl RegInstArgs {
    pub fn arr(index: u16, max_dim: u16, range: Option<(String, GenericRange)>) -> Self {
        if let Some((name, range)) = range {
            RegInstArgs::Arr(ArrayIdx::Gen(index, range, name))
        } else {
            RegInstArgs::Arr(ArrayIdx::Inst(index, max_dim))
        }
    }
    pub fn arr_def(index: u16, dim: u16) -> Self {
        RegInstArgs::Arr(ArrayIdx::Def(index, dim))
    }
}


/// Register instance
#[derive(Clone, Debug)]
pub struct RifRegInst {
    /// Register type
    pub reg_type: String,
    /// Register instance name
    pub reg_name: String,
    /// Register group instance name
    pub group_name: String,
    /// Register group type
    pub group_type: String,
    /// Defines which part of the register logic is external
    pub external: ExternalKind,
    /// Defines hardware pulse generated on access (read/write/both)
    pub pulse: Vec<RegPulseKind>,
    /// Register instance description
    pub description: Description,
    /// Register definition description (common to all instances )
    pub base_description: Description,
    /// Interrupt configuration
    pub intr_info: (InterruptRegKind, String),
    /// Suffix identifying a derived interrupt register in RTL signals and type names (empty otherwise)
    pub intr_suffix: String,
    /// Instance address inside a page
    pub addr: u64,
    /// reset value
    pub reset: u128,
    /// List of fields
    pub fields: Vec<RifFieldInst>,
    /// Software access
    pub sw_access: Access,
    /// Hardware access
    pub hw_access: Access,
    /// Pair index/dimension of the instance in a register array.
    pub array: ArrayIdx,
    /// Index used for partial field
    pub group_idx: usize,
    /// Visibility of register: hidden removes register from doc, reserved force name to rsvd_xx in doc and disabled force register to read-only
    pub visibility: Visibility,
    /// Indicates if the register instance is controlled by a parameter
    pub optional: Option<(LogicExpr, Access)>,
    /// RIF name containing the register definition if it comes from an include
    pub incl: Option<String>,
}

impl RifRegInst {
    pub fn new(
        def: &RegDef,
        addr: u64,
        inst: Option<&RegInst>,
        args: RegInstArgs,
        incl: Option<String>,
        rifs: &mut RifsInfo,
    ) -> Result<Option<Self>, String> {
        let inst_name: String;
        let group_name: String;

        if let Some(i) = inst {
            inst_name = i.inst_name.to_owned();
            group_name =
                if i.group_name.is_empty() {def.get_group_name().to_owned()}
                else {i.group_name.to_owned()};
        } else {
            inst_name = def.name.to_owned();
            group_name = def.get_group_name().to_owned();
        }
        let mut sw_access = Access::NA;
        let mut hw_access = Access::NA;
        for f in def.fields.iter() {
            sw_access.updt((&f.sw_kind).into());
            hw_access.updt(f.hw_acc);
        }
        let intr_info;
        let reg_name;
        if let RegInstArgs::Intr(kind,idx,is_auto) = args {
            rifs.intr_sfx.validate_names(&def.name, &def.interrupt)?;
            let intr_name = if idx > 0 && !def.interrupt[idx].name.is_empty() {format!("_{}",def.interrupt[idx].name)} else {"".to_owned()};
            let alt_name = if idx > 0 && is_auto {&intr_name} else {""};
            let suffix = if is_auto {rifs.intr_sfx.inst_suffix(kind, &def.interrupt[idx])} else {String::new()};
            reg_name = format!("{inst_name}{alt_name}{suffix}",);
            intr_info = (kind, intr_name.to_owned());
        } else {
            reg_name = inst_name;
            intr_info = (InterruptRegKind::None,"".to_owned());
        };
        let intr_suffix = intr_info.0.get_suffix(&rifs.intr_sfx);
        let params = &rifs.params;
        let param_gen = rifs.param_gen();
        let description = if let RegInstArgs::Arr(idx) = &args {
            let Some(f0) = def.fields.first() else {return Err(format!("Register {reg_name} has no fields !"));};
            // A single scalar field in a register array folded into the field is described as a slice of a bus
            let desc_idx = if def.array_kind != RegArrayKind::Inst && def.fields.len() == 1 && f0.array.value(params)? == 0 {
                DescIdx::reg_bus(f0.width(param_gen)?.into() ,idx.idx())
            } else {
                DescIdx::array(idx.idx())
            };
            def.description.interpolate(desc_idx)
        } else {
            def.description.to_owned()
        };
        let array =  if let RegInstArgs::Arr(idx) = &args {idx} else {&ArrayIdx::Def(0,0)};
        let optional = if let ArrayIdx::Gen(_,range,gen_name) = &array {
            if array.idx() > range.min {
                Some((LogicExpr::gt(gen_name.to_owned().into(), (array.idx(), range.max).into()), def.optional_acc))
            } else {
                None
            }
        } else {
            None
        };
        let intr_kind = intr_info.0.to_owned();
        let mut r = RifRegInst {
            reg_type: def.name.to_owned(),
            reg_name,
            sw_access,
            hw_access,
            pulse: def.pulse.clone(),
            external: def.external,
            group_type: def.get_group_name().to_owned(),
            group_name,
            description,
            base_description: def.description.no_dollar(),
            intr_info,
            intr_suffix,
            addr,
            reset: 0,
            group_idx: 0,
            fields: Vec::new(),
            array: array.to_owned() ,
            optional,
            visibility: def.visibility,
            incl
        };
        let mut next_lsb = 0;
        let reg_array_idx = r.def_idx();
        // Index of the register in an array of register instances (`{N}` in the definition or array in the instance):
        // used to interpolate the field description and to select the field reset value
        let reg_inst_idx = if r.array.is_def() {None} else {r.array.opt_idx()};
        if def.array_kind == RegArrayKind::Inst {
            let nb_inst = r.array.dim().max(1) as usize;
            for f in def.fields.iter().filter(|f| f.reset.len() > 1) {
                // Scalar field: one value per instance. Field array: same values for all instances, or one list per instance
                let nb_field = f.array.value_g(param_gen).map_err(|msg| format!("{msg} (register {}.{})", def.name, f.name))? as usize;
                let valid = if nb_field == 0 {f.reset.len() == nb_inst} else {f.reset.len() == nb_field || f.reset.len() == nb_field * nb_inst};
                if !valid {
                    return Err(format!(
                        "Field {}.{} has {} reset values but the register array has {} instances (and the field {} elements): use a single value, or one value per instance (or per field element and instance)",
                        def.name, f.name, f.reset.len(), nb_inst, nb_field
                    ));
                }
            }
        }
        // let param_gen = rifs.param_gen();
        for f in def.fields.iter() {
            let array_size = f.array.value_g(param_gen).map_err(|msg| format!("{msg} (register {}.{})", def.name, f.name))? as u16;
            let nb = array_size.max(1);
            // Index of the first field element: arrays folded into the fields continue over the registers of the array, while each register instance has its own elements
            let offset = if r.array.is_def() {r.array.idx() * nb} else {0} + f.partial.1;
            for i in 0..nb {
                let arr_idx =
                    if array_size > 0 {
                        if r.array.dim()>0 && r.array.is_def() {Some(ArrayIdx::Def(i,offset))}
                        else {Some(ArrayIdx::Inst(i,offset))}
                    } else { None };
                if let Some(fi) = RifFieldInst::new(f, intr_kind, &mut next_lsb, rifs, reg_array_idx, reg_inst_idx, arr_idx)? {
                    r.fields.push(fi);
                }
            }
        }
        // Check overlapping fields
        if let Some((f0,f1)) = r.find_overlapping_fields().next() {
            return Err(format!("Fields {} and {} overlaps without exclusive access !", f0.name(), f1.name()));
        }
        // Force Description & Reset value in case of derived interrupt register
        if let RegInstArgs::Intr(kind,idx,_) = args {
            let info = if kind.is_derived() {def.interrupt[idx].get_rst_desc(kind)} else {None};
            if let Some(info) = info {
                if !info.1.is_empty(false) {
                    r.base_description = info.1.no_dollar();
                    r.description = info.1.interpolate(idx.into());
                }
                r.sw_access = if kind.is_pending() {Access::RO} else {Access::RW};
                r.hw_access = Access::NA;
                r.reset = info.0.compile(false, 0, &rifs.params, None)?.to_u128(128);
                for f in r.fields.iter_mut() {
                    let w = f.width.value();
                    let val : u128 = (r.reset >> f.lsb) & ((1<<w)-1);
                    f.reset = if f.is_signed() {
                        let val_signed = val as i128 - if val >= (1<<(w-1)) {(1<<w) as i128} else {0};
                        ResetVal::Signed(val_signed)
                    } else {
                        ResetVal::Unsigned(val)
                    };
                    match kind {
                        InterruptRegKind::Enable |
                        InterruptRegKind::Mask   => f.sw_kind = FieldSwKind::ReadWrite,
                        InterruptRegKind::Pending => f.sw_kind = FieldSwKind::ReadOnly,
                        _ => {},
                    }
                    f.hw_kind.clear();
                }
            }
        }

        // Handle override settings
        if let Some(inst) = inst && let Some(ovr_base) = inst.get_ovr(&r.array) {
            // Merge the override for the whole register with the one specific to current index
            let ovr_def = inst.reg_override.get(&None);
            let ovr = ovr_base.merge(ovr_def);
            // Override description and ainterpolate it with current index
            if let Some(desc) = &ovr.description {
                r.description = if let Some(i) = r.array.opt_idx() {
                    desc.interpolate(i.into())
                } else {
                    desc.clone()
                };
            }
            if !ovr.optional.is_empty() {
                match ovr.optional.eval_with_gen(&rifs.params, &rifs.generics)? {
                    // If optional evaluate to 0, skip register instance
                    ExprValue::Value(0) => {return Ok(None);}
                    // For generic array, add conditional instance with the proper access when register is disabled
                    ExprValue::Range(name, _) => {
                        let acc = ovr.optional_acc.unwrap_or(def.optional_acc);
                        r.optional = Some((LogicExpr::generic_en(&name), acc));
                    }
                    ExprValue::Value(_) => {}
                }
            }
            if let Some(v) = ovr.visibility {
                r.visibility = v;
            }
            if let Some(hw_access) = ovr.hw_acc {
                r.hw_access = hw_access;
            }
            // Field override : Description, optional visbility, reset, limit, info
            // The name of a field array applies to all its elements, while a name with an index applies only to this element
            for (k,ovr_f) in ovr.fields.iter() {
                let targets: Vec<usize> = r.fields.iter().enumerate()
                    .filter(|(_,field)| field.name == *k || field.name() == *k)
                    .map(|(i,_)| i)
                    .collect();
                if targets.is_empty() {
                    return Err(
                        format!("Field {k} must exist in {} | Fields available {:?}",
                            r.reg_type, r.fields.iter().map(|f| f.name()).collect::<Vec<String>>() )
                    );
                }
                for i in targets {
                    let reg_field = &mut r.fields[i];
                    if let Some(desc) = &ovr_f.description {
                        let desc_idx =
                            if reg_field.array.dim() > 1 {DescIdx::Array(reg_field.array.idx())}
                            else if r.array.dim() > 1 {DescIdx::Array(r.array.idx())}
                            else {DescIdx::None};
                        reg_field.description = desc.interpolate(desc_idx);
                    }
                    if let Some(visibility) = ovr_f.visibility {
                        reg_field.visibility = visibility;
                    }
                    reg_field.apply_optional(&ovr_f.optional, rifs)?;
                    let enum_def : Option<&EnumDef> = reg_field.enum_kind.get_def(&rifs.enums);
                    match &ovr_f.reset {
                        ResetValOverride::Reset(list) => {
                            reg_field.reset = reg_field.override_reset(list, &r.array)
                                .map_err(|msg| format!("{msg} (register {}, override of field {k})", r.reg_name))?
                                .compile(reg_field.is_signed(), reg_field.nb_frac, &rifs.params, enum_def)?;
                        }
                        ResetValOverride::Disable(list) => {
                            reg_field.reset = reg_field.override_reset(list, &r.array)
                                .map_err(|msg| format!("{msg} (register {}, override of field {k})", r.reg_name))?
                                .compile(reg_field.is_signed(), reg_field.nb_frac, &rifs.params, enum_def)?;
                            reg_field.visibility = Visibility::Disabled;
                        },
                        // Nothing
                        ResetValOverride::None => {},
                    }
                    if let Some(limit) = &ovr_f.limit {
                        reg_field.limit = limit.compile(reg_field.is_signed(), reg_field.nb_frac, &rifs.params, enum_def)?;
                    }
                }
            }
        }

        // get the register value once all override were applied
        for f in r.fields.iter() {
            if f.is_partial() {
                if f.is_password() {
                    return Err(format!("Field {} is defined as password and partial: this is not supported !", f.name()));
                } else if f.is_counter() {
                    return Err(format!("Field {} is defined as counter and partial: this is not supported !", f.name()));
                }
                r.group_idx = rifs.partials.push(&r.group_type, &r.group_name, PartialFieldInfo::new(f));
            }
            let w = f.width.value() as u8;
            let mut reset = f.reset.to_u128(w);
            if f.array.dim() == 0 && let Some(idx) = r.def_idx() {
                reset = (reset >> (idx * w as u16)) & ((1<<w)-1);
            }
            r.reset |= reset << f.lsb;
        }

        // Sort vector in ascending order of position
        r.fields.sort_unstable_by_key(|f| f.lsb);
        Ok(Some(r))
    }

    /// Find all field overlapping with another without exclusive access
    /// Return an iterator on pair of fields
    pub fn find_overlapping_fields(&self) -> impl Iterator<Item = (&RifFieldInst,&RifFieldInst)> {
        self.fields.iter().enumerate()
            .flat_map(|(i, f0)| {
                self.fields.iter().skip(i + 1)
                    .filter(move |f1| f0.overlaps_with(f1))
                    .map(move |f1| (f0, f1))
            })
    }

    /// Flag when a register uses an external implementation
    pub fn is_external(&self) -> bool {
        self.external.is_rw()
    }

    pub fn is_intr(&self) -> bool {
        self.intr_info.0.is_base()
    }

    pub fn is_intr_derived(&self) -> bool {
        self.intr_info.0.is_derived()
    }

    /// Flag when a register needs a decode signal
    /// The decode signal is not needed when the whole register is read-only,
    /// not external, without pulse access and with no clr/set fields
    pub fn has_decode(&self) -> bool {
        self.sw_access.is_writable() ||
        !self.pulse.is_empty() ||
        !self.external.is_none() ||
        self.fields.iter().any(|f| f.sw_kind.is_clr() || f.sw_kind.is_set())
    }

    /// Flag when a register needs to implement a sequential process
    pub fn has_proc(&self) -> bool {
        for field in self.fields.iter() {
            if field.is_sw_write() || field.is_hw_write() {
                return true;
            }
        }
        false
    }

    /// Return the register type with interrupt suffix when register is a derived interrupt
    pub fn expanded_type_name(&self) -> String {
        if self.intr_info.0.is_derived() {
            format!("{}{}", self.reg_type, self.intr_suffix)
        } else {
            self.reg_type.to_owned()
        }
    }

    /// Return a name with index array concatenated
    pub fn name(&self) -> String {
        if self.array.dim() > 0 {
            format!("{}{}",self.reg_name, self.array.idx())
        } else {
            self.reg_name.to_owned()
        }
    }

    /// Return register name with definition index array in bracket
    pub fn name_i(&self) -> String {
        if self.array.dim() > 0 {
            format!("{}[{}]",self.reg_name, self.array.idx())
        } else {
            self.reg_name.to_owned()
        }
    }

    /// Return group name with with optional interrupt base suffix
    pub fn group_name(&self) -> String {
        format!("{}{}", self.group_name, self.intr_info.1)
    }

    /// Return a group name with instance index array in bracket
    pub fn group_name_i(&self) -> String {
        if let ArrayIdx::Inst(idx,_) = self.array {
            format!("{}[{idx}]", self.group_name)
        } else {
            self.group_name.to_owned()
        }
    }

    /// Return a one-line description of the register
    pub fn get_desc_short(&self, is_public: bool) -> String {
        self.description.get_short(is_public)
    }

    /// True when register is defined as an array
    pub fn is_reg_def(&self) -> bool {
        if let ArrayIdx::Def(_,dim) = self.array {
            dim > 0
        } else {
            false
        }
    }

    /// Return index in a definition array (None if not a defintiion array)
    pub fn def_idx(&self) -> Option<u16> {
        if self.array.dim_def() > 0 {
            Some(self.array.idx())
        } else {
            None
        }
    }

    /// Find a field by name
    pub fn find_field(&self, name: &str, idx: u16) -> Option<&RifFieldInst> {
        let reg_idx = if self.is_reg_def() {self.array.idx()} else {0};
        self.fields.iter()
            .find(|fi| {
                let fi_idx = fi.array.idx() - reg_idx*fi.array.dim();
                fi.name==name && fi_idx==idx
            })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldWidth {
    Value(u16),
    Generic((String,GenericRange)),
}

impl FieldWidth {
    /// Create FieldWidth from position definition (for field width)
    pub fn from_pos(value: u16, pos: &FieldPos, generics: &GenericValues) -> Self {
        match pos {
            FieldPos::MsbLsb(_) => FieldWidth::Value(value),
            FieldPos::LsbSize((_,w)) |
            FieldPos::Size(w) => {
                if let Width::Param(name) = w && let Some(g) = generics.get(name) {
                    FieldWidth::Generic((name.clone(), g.clone()))
                } else {
                    FieldWidth::Value(value)
                }
            }
        }
    }

    /// Create FieldWidth from Width definition (for field array size)
    pub fn from_width(value: u16, width: &Width, generics: &GenericValues) -> Self {
        match width {
            Width::Value(_) => FieldWidth::Value(value),
            Width::Param(name) => {
                if let Some(g) = generics.get(name) {
                    FieldWidth::Generic((name.clone(), g.clone()))
                } else {
                    FieldWidth::Value(value)
                }
            }
        }
    }

    /// Return a field value
    pub fn value(&self) -> u16 {
        match self {
            FieldWidth::Value(v) => *v,
            FieldWidth::Generic((_,r)) => r.max,
        }
    }

    /// Increment value
    pub fn incr(&mut self, s: u16) -> Result<(), String> {
        match self {
            FieldWidth::Value(v) => {
                *v += s;
                Ok(())
            }
            FieldWidth::Generic((n,_)) => {
                Err(format!("Generic width {n} used in unsupported context ! (Partial ?)"))
            }
        }
    }

    /// Check if the field width is defined by
    pub fn is_generic(&self) -> bool {
        matches!(self, FieldWidth::Generic(_))
    }

}

#[derive(Clone, Debug)]
pub struct RifFieldInst {
    pub name: String,
    pub lsb: u8,
    pub width: FieldWidth,
    pub base_description: Description,
    pub description: Description,
    pub reset: ResetVal,
    pub sw_kind: FieldSwKind,
    pub hw_kind: Vec<FieldHwKind>,
    pub hw_access: Access,
    pub visibility: Visibility,
    /// Enumerate type
    pub enum_kind: EnumKind,
    /// Partial definition (bus/array)
    pub partial: (Option<u16>, u16),
    pub array: ArrayIdx,
    pub nb_frac: isize,
    pub limit: Limit,
    /// Name of the generic enabling the field: when 0 the field is forced to its reset value (None when always enabled)
    pub optional: Option<String>,
}

impl RifFieldInst {

    pub fn new(
        field: &Field,
        intr_kind: InterruptRegKind,
        next_lsb: &mut u8,
        rifs: &RifsInfo,
        reg_array: Option<u16>,
        reg_inst: Option<u16>,
        field_array: Option<ArrayIdx>,
    ) -> Result<Option<Self>,String> {
        let params = &rifs.params;
        let param_gen = rifs.param_gen();

        let (mut lsb, width) = match &field.pos {
            FieldPos::MsbLsb((m, l)) => (l.value(params)?, m.value(params)? - l.value(params)? + 1),
            FieldPos::LsbSize((l, w)) => (l.value(params)?, w.value_g(param_gen)?),
            FieldPos::Size(w) => (*next_lsb, w.value_g(param_gen)?),
        };
        let enum_def = field.enum_kind.get_def(&rifs.enums);
        // Check enum fit on the field size
        if let Some(def) = enum_def {
            let max_value = def.values.iter().map(|v| v.value).max().unwrap_or(0);
            if (u8::BITS - max_value.leading_zeros()) > width as u32 {
                return Err(format!("Field {} has a width of {width} bits but enum {} has a max value of {max_value}", field.name, def.name));
            }
        }
        // Get reset value (could be defined as a param, a float or an enum)
        // In an array of register instances, a list of reset values gives one value per register instance
        let rst_inst = if field.reset.len() > 1 {reg_inst.unwrap_or(0) as usize} else {0};
        let mut reset = field.reset.get(rst_inst)
            .unwrap_or_default()
            .compile(field.signed, field.nb_frac, params, enum_def)
            .map_err(|msg| format!("{msg} in reset value of field {}", field.name))?;
        let idx : ArrayIdx;
        // Create format string for description
        let s = if field.signed {'s'} else {'u'};
        let format_str = format!("{s}{}.{}", width, field.nb_frac);
        let desc: Description;
        let desc_idx : DescIdx;
        let desc_idx_base : DescIdx;
        // For array, adjust the increment when needed
        if let Some(array) = field_array {
            let incr = if field.array_pos_incr < width {
                width
            } else {
                field.array_pos_incr
            };
            lsb += array.idx() as u8 * incr;

            // Get the reset value if enough value are provided
            // If the reset size is the same as a register field array size, then repeat reset modulo the field array size
            // If the reset size is bigger then a register field array size, and the index is out-of-range, then skip field instance
            // (otherwise simply repeat the one at indice 0)
            let field_array_dim = field.array.value_g(param_gen).map_err(|msg| format!("{msg} (Field {})", field.name))? as usize;
            // In an array of register instances, a list holding one sub-list per register instance uses the sub-list of the current register
            let rst_reg_off = match reg_inst {
                Some(r) if field.reset.len() > field_array_dim && (r as usize + 1) * field_array_dim <= field.reset.len() => r as usize * field_array_dim,
                _ => 0,
            };
            let mut rst_idx = array.idx() as usize
                        + if array.is_def() {array.dim() as usize} else {rst_reg_off};
            if rst_idx > field.reset.len() && field.reset.len() == field_array_dim {
                rst_idx %= field_array_dim;
            }
            if field.reset.len() > rst_idx {
                reset = field.reset.get(rst_idx)
                    .unwrap_or_default()
                    .compile(field.signed, field.nb_frac, params, enum_def)?;
            } else if field.reset.len() > field_array_dim {
                return Ok(None);
            }
            let i = array.dim() + array.idx();
            idx = ArrayIdx::Def(i,field_array_dim as u16);
            desc_idx = i.into();
            desc_idx_base = desc_idx;
            desc = field.description.with_format(&format_str);
        } else {
            idx = ArrayIdx::Def(0,0);
            desc = if let Some(intr_desc) = &field.intr_desc {
                let desc_ = match intr_kind {
                    InterruptRegKind::Enable  => &intr_desc.enable,
                    InterruptRegKind::Mask    => &intr_desc.mask,
                    InterruptRegKind::Pending => &intr_desc.pending,
                    _ => &field.description
                }.to_owned();
                if desc_.is_empty(false) {field.description.to_owned()} else {desc_}
            } else {
                field.description.with_format(&format_str)
            };
            desc_idx = match (reg_array, reg_inst) {
                (Some(i), _) => DescIdx::reg_bus(width as u16,i),
                (None, Some(i)) => DescIdx::array(i),
                (None, None) => DescIdx::None,
            };
            desc_idx_base = if let Some(i) = reg_array {DescIdx::field_bus(width as u16,i)} else {DescIdx::None};
        }
        let description = desc.interpolate(desc_idx);
        let base_description = desc.interpolate(desc_idx_base).no_dollar();
        // Ensure SW/HW access are compatible (i.e. write control mechanism if both access are write)
        let mut hw_kind = field.hw_kind.to_owned();
        if let Some(kind) = field.get_auto_hw_kind(param_gen) {
            hw_kind.push(kind);
        }
        // Compile value containing resetVal in case they use parameters
        let limit = field.limit.compile(field.signed, field.nb_frac, params, enum_def).expect("Unknown parameter in limit !");
        let mut sw_kind = field.sw_kind.to_owned();
        if let FieldSwKind::Password(info) = &mut sw_kind {
            info.once = info.once.as_ref().map(|r| (&r.compile(field.signed, field.nb_frac, params, enum_def).expect("Unknown parameter in limit !")).into());
            info.hold = info.hold.as_ref().map(|r| (&r.compile(field.signed, field.nb_frac, params, enum_def).expect("Unknown parameter in limit !")).into());
        }

        let visibility = field.visibility.compile(params);

        *next_lsb += width;
        let width = FieldWidth::from_pos(width as u16, &field.pos, &rifs.generics);
        let mut field_inst = RifFieldInst {
            name: field.name.to_owned(),
            base_description,
            description,
            reset,
            sw_kind,
            hw_kind,
            hw_access: field.hw_acc,
            visibility,
            enum_kind: field.enum_kind.clone(),
            limit,
            partial: field.partial,
            nb_frac: field.nb_frac,
            lsb,
            width,
            array: idx,
            optional: None,
        };
        // Optional field evaluating to 0 is disabled (i.e. forced to its reset value)
        field_inst.apply_optional(&field.optional, rifs)?;
        Ok(Some(field_inst))
    }

    /// Select, in the list of reset values of an override, the one of this field element.
    /// `reg_array` is the index of the register instance containing the field.
    /// Like in the field definition:
    /// - a single value is used by all elements and all register instances
    /// - a scalar field in an array of register instances has one value per register instance
    /// - a field array has one value per element (same for all register instances), or one value per element for each register instance (instance 0 first)
    /// - a field array folded into an array of registers (`reg[N]`) has either one value per element of a register, or one per element of all registers
    pub fn override_reset<'a>(&self, list: &'a [ResetValP], reg_array: &ArrayIdx) -> Result<&'a ResetValP, String> {
        let nb = list.len();
        if nb == 1 {
            return Ok(&list[0]);
        }
        let field_dim = self.array.dim() as usize;
        let reg_dim = reg_array.dim() as usize;
        // Elements of a folded field array are numbered over all registers, while register instances have their own elements
        let folded = reg_array.is_def() && reg_dim > 0;
        let reg_idx = if reg_array.is_def() {0} else {reg_array.idx() as usize};
        let elem = self.array.idx() as usize;
        // Accepted sizes of the list, besides a single value
        let mut valid = Vec::new();
        let idx = if field_dim == 0 {
            if reg_dim > 0 && !folded {valid.push(reg_dim);}
            (valid.contains(&nb)).then_some(reg_idx)
        } else {
            valid.push(field_dim);
            if reg_dim > 0 {valid.push(reg_dim * field_dim);}
            if nb == field_dim {Some(elem % field_dim)}
            else if nb == reg_dim * field_dim {Some(if folded {elem} else {reg_idx * field_dim + elem})}
            else {None}
        };
        valid.retain(|&v| v > 1);
        valid.dedup();
        idx.map(|i| &list[i]).ok_or_else(|| {
            if valid.is_empty() {
                let kind = if field_dim == 0 {"is not an array"} else {"has a single element"};
                format!("{nb} reset values provided but field {} {kind}: use a single value", self.name)
            } else {
                format!("{nb} reset values provided for field {}: expected 1 or {}",
                    self.name, valid.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" or "))
            }
        })
    }

    /// Apply an optional condition: a field is disabled when the condition is 0
    /// When the condition is a single generic, the field is enabled depending on the generic value
    pub fn apply_optional(&mut self, cond: &ExprTokens, rifs: &RifsInfo) -> Result<(), String> {
        if cond.is_empty() {
            return Ok(());
        }
        let value = cond.eval_with_gen(&rifs.params, &rifs.generics)
            .map_err(|e| match e {
                ExprError::Malformed => format!("Malformed optional condition on field {}: a generic can only be used alone", self.name),
                e => format!("{} in optional of field {}", String::from(e), self.name),
            })?;
        match value {
            ExprValue::Value(0) => self.visibility = Visibility::Disabled,
            ExprValue::Value(_) => {}
            // Generic always (resp. never) enabled over its range do not need any condition
            ExprValue::Range(_, r) if r.min > 0 => {}
            ExprValue::Range(_, r) if r.max == 0 => self.visibility = Visibility::Disabled,
            ExprValue::Range(name, _) => {
                if self.is_password() || self.is_counter() || self.is_partial() {
                    return Err(format!("Field {}: optional on a generic ({name}) is not supported for password, counter or partial field", self.name));
                }
                match &self.optional {
                    Some(n) if *n != name => {
                        return Err(format!("Field {}: optional can only depend on one generic ({n} and {name} found)", self.name));
                    }
                    _ => self.optional = Some(name),
                }
            }
        }
        Ok(())
    }

    /// Check if field position overlap with another field
    /// And their access are not exclusive
    pub fn overlaps_with(&self, other: &RifFieldInst) -> bool {
        self.lsb.max(other.lsb) <= self.msb().min(other.msb()) && !self.exclusive_with(other)
    }

    /// Check if field has exclusive software access with an other
    pub fn exclusive_with(&self, other: &RifFieldInst) -> bool {
        (self.sw_kind==FieldSwKind::ReadOnly && other.sw_kind==FieldSwKind::WriteOnly) ||
        (other.sw_kind==FieldSwKind::ReadOnly && self.sw_kind==FieldSwKind::WriteOnly)
    }

    /// Generate an unused field (used as padding inside a register)
    pub fn new_unused(lsb: u8, width: u16) -> Self {
        RifFieldInst {
            name: format!("rsvd{lsb}"), lsb,
            width: FieldWidth::Value(width),
            base_description: "Reserved".into(),
            description: "Reserved".into(),
            reset: ResetVal::Unsigned(0),
            sw_kind: FieldSwKind::ReadOnly,
            hw_kind: Vec::new(),
            hw_access: Access::RO,
            visibility: Visibility::Unused,
            enum_kind: EnumKind::None,
            partial: (None, 0),
            nb_frac: 0,
            array: ArrayIdx::default(),
            limit: Limit::default(),
            optional: None,
        }
    }

    #[inline]
    /// Flag when a field has a limit constraint
    pub fn width(&self) -> u16 {
        self.width.value()
    }

    /// Flag when a field is split on multiple register
    pub fn is_partial(&self) -> bool {
        self.partial.0.is_some()
    }

    /// Flag when a field is disabled
    pub fn is_disabled(&self) -> bool {
        self.visibility.is_disabled()
    }

    /// Flag when a field is reserved
    pub fn is_reserved(&self) -> bool {
        self.visibility.is_reserved()
    }

    /// Description of the field instance (interpolated with its index), empty for a reserved field when public
    pub fn desc(&self, is_public: bool) -> &Description {
        if is_public && self.is_reserved() {&EMPTY_DESCRIPTION} else {&self.description}
    }

    /// Description of the field definition, empty for a reserved field when public
    pub fn base_desc(&self, is_public: bool) -> &Description {
        if is_public && self.is_reserved() {&EMPTY_DESCRIPTION} else {&self.base_description}
    }

    /// Flag when the field can be written by software
    pub fn is_sw_write(&self) -> bool {
        self.sw_kind!=FieldSwKind::ReadOnly
    }

    /// Flag when the field can be written by hardware
    pub fn is_hw_write(&self) -> bool {
        if self.width() > 1 {
            self.hw_kind.iter().any(|k| *k!=FieldHwKind::ReadOnly)
        } else {
            self.hw_kind.iter().any(|k| k.has_write_mod() || k.is_counter() || k.is_interrupt())
        }
        // !self.hw_kind.is_empty()
    }

    /// Flag when a field is signed
    pub fn is_signed(&self) -> bool {
        matches!(self.reset, ResetVal::Signed(_))
    }

    /// Flag when a field has a limit constraint
    pub fn has_limit(&self) -> bool {
        !self.limit.is_none()
    }

    /// Flag when a field has a limit checked in hardware (kind Hardware or Skip):
    /// an invalid write must not update the register
    pub fn has_hw_limit(&self, limit_cfg: RtlLimitCfg) -> bool {
        limit_cfg.field_limit(self).is_some_and(|l| l.is_hw())
    }

    /// Flag when a field has a limit which generates a bus error on invalid write
    pub fn has_limit_error(&self, limit_cfg: RtlLimitCfg) -> bool {
        limit_cfg.field_limit(self).is_some_and(|l| l.has_bus_error())
    }

    /// Flag when a field is a counter
    pub fn is_counter(&self)  -> bool {
        self.hw_kind.iter().any(|x| x.is_counter())
    }

    /// Return the counter info if it exist
    pub fn counter_info(&self)  -> Option<&CounterInfo> {
        self.hw_kind.iter()
            .find_map(|x|
                if let FieldHwKind::Counter(info) = x {Some(info)}
                else {None}
            )
    }

    /// Flag when a field is a password
    pub fn is_password(&self) -> bool {
        self.sw_kind.is_password()
    }

    /// Return the counter info if it exist
    pub fn password_info(&self)  -> Option<&PasswordInfo> {
        if let FieldSwKind::Password(info) = &self.sw_kind {
            Some(info)
        } else {
            None
        }
    }

    /// Flag field which has a Hardware Write Enable
    pub fn has_write_mod(&self) -> bool {
        self.hw_kind.iter().any(|x| x.has_write_mod())
    }

    /// Return the field position MSB
    pub fn msb(&self) -> u8 {
        self.lsb + self.width() as u8 - 1
    }

    /// Return the field partial LSB
    pub fn partial_lsb(&self) -> u16 {
        self.partial.0.unwrap_or(0)
    }

    /// Return a suffix _lsb if partial else an empty string
    pub fn partial_suffix(&self) -> String {
        if let Some(partial_pos) = self.partial.0 {
            format!("_{partial_pos}")
        } else {
            "".to_owned()
        }
    }

    /// Return a signal range if partial or part of an array
    pub fn to_range(&self, reg_idx: Option<u16>, array_en: bool) -> Option<SignalRange> {
        let w = self.width() as u8; // TODO: maybe re-evaluate how much we can push the idea of a width more than 128 ...
        if let (Some(lsb),_) = &self.partial {
            let lsb = *lsb as u8;
            Some(SignalRange::new(lsb, w - 1 + lsb))
        } else if self.array.dim() == 0 && let Some(idx) = reg_idx {
            let lsb = w * idx as u8;
            let msb = w * (idx as u8+1) - 1;
            Some(SignalRange::new(lsb, msb))
        } else if array_en && self.array.dim() > 0 {
            Some(SignalRange::new_bit(self.array.idx() as u8))
        } else if let FieldWidth::Generic((n,_)) = &self.width {
            Some(SignalRange::new_gen(n.clone(), 0))
        } else {
            None
        }
    }

    /// Return name with index in bracket if part of an array
    pub fn name(&self) -> String {
        if self.array.dim() > 0 {
            format!("{}[{}]", self.name, self.array.idx())
        } else {
            self.name.to_owned()
        }
    }

    /// Return name with index without bracket if part of an array
    pub fn name_flat(&self) -> String {
        if self.array.dim() > 0 {
            format!("{}{}", self.name, self.array.idx())
        } else {
            self.name.to_owned()
        }
    }

    /// Return a bit mask on 128b corresponding to the field width
    pub fn mask(&self) -> u128 {
        (1<<self.width())-1
    }

    pub fn init_from_reg_rst(&mut self, reg_rst: u128) {
        let val = reg_rst >> self.lsb;
        if self.is_signed() {
            let w = (self.width() * self.array.dim().max(1)) as u8;
            // Use a width corresponding to the whold field array (maxred at 128b, the max register size supported)
            self.reset = ResetVal::new_signed(val, w.min(128));
        } else {
            self.reset = ResetVal::Unsigned(val);
        }
    }

    /// return reset value on 128b taking into account expanded field
    pub fn reset(&self, reg_def_idx: Option<u16>) -> u128 {
        let r = self.reset.to_u128(self.width() as u8);
        let idx = if self.array.dim() == 0 {reg_def_idx} else {None};
        if let Some(idx) = idx {
            (r >> (self.width() * idx)) & self.mask()
        } else {
            r
        }
    }

    /// return reset value type taking into account expanded field
    pub fn reset_val(&self, reg_def_idx: Option<u16>) -> ResetVal {
        if let Some(idx) = reg_def_idx {
            // get the whole 128b reset value to handle array cases
            let r = self.reset.to_u128(0);
            // Extract field reset value based on the field index
            let rm = (r >> (self.width() * idx)) & self.mask();
            if self.is_signed() {
                ResetVal::new_signed(rm, self.width() as u8)
            } else {
                ResetVal::Unsigned(rm)
            }
        } else {
            self.reset.clone()
        }
    }

    /// return reset value in a string: hexa/decimal are chosen automatically based on width
    pub fn reset_str(&self, reg_def_idx: Option<u16>) -> String {
        let idx = if self.array.dim() == 0 {reg_def_idx} else {None};
        val_str(self.reset(None), self.width(), self.is_signed(), idx)
    }

    /// Return interrupt trigger for the field
    /// If no interrupt trigger is found return a default one
    pub fn intr_trig(&self, reg_trig: InterruptTrigger) -> InterruptTrigger {
        self.hw_kind.iter()
            .find_map(|k| if let FieldHwKind::Interrupt(t) = k {Some(t.to_owned())} else {None})
            .unwrap_or(reg_trig)
    }
}

/// Display a value with certain width either in decimal or hex
/// The format is chosen automatically based on the width of the value
pub fn val_str(val: u128, width: u16, is_signed: bool, reg_def_idx: Option<u16>) -> String {
    let w = (width >> 2) as usize;
    let mut v = val;
    if let Some(idx) = reg_def_idx {
        v = (v >> (width * idx)) & ((1<<width)-1);
    }
    if width > 12 || reg_def_idx.is_some() {
        format!("0x{v:0w$X}")
    } else if is_signed && width > 1 && v >= 1<<(width-1) {
        format!("{}", v as i128 - (1<<(width)))
    } else {
        format!("{v}")
    }
}

#[derive(Clone, Debug)]
/// Partial field info used to recover the complete field reset value
/// and check the whole field is properly defined
pub struct PartialFieldInfo {
    /// Field name
    pub name: String,
    /// Position in the whole field
    pub lsb: u16,
    /// Width of the partial field
    pub width: u16,
    /// Reset value
    pub reset: u128
}

impl PartialFieldInfo {
    pub fn new(inst: &RifFieldInst) -> Self {
        PartialFieldInfo {
            name: inst.name.to_owned(),
            lsb: inst.partial.0.unwrap_or(0),
            width: inst.width(),
            reset: inst.reset.to_u128(inst.width() as u8),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PartialFieldInfos(Vec<(String,Vec<PartialFieldInfo>)>);
impl PartialFieldInfos {

    /// Merge all partial info of a field to get the whole width and reset value
    pub fn merge(&self, field_name: &str, is_signed: bool) -> (u16,Vec<ResetVal>) {
        let mut width = 0_u16;
        let mut resets : Vec<ResetVal> = Vec::with_capacity(self.0.len());
        for group in self.0.iter() {
            let mut reset = 0_u128;
            // TODO: check fully defined
            for f in group.1.iter().filter(|f| f.name == field_name) {
                let width_l = f.lsb + f.width;
                if width_l > width {
                    width = width_l;
                }
                reset |= f.reset << f.lsb;
            }
            resets.push(
                if is_signed {ResetVal::Signed(reset as i128)}
                else {ResetVal::Unsigned(reset)}
            );
        }
        (width,resets)
    }

}

/// Dictionnary of partial fields
#[derive(Clone, Debug, Default)]
pub struct PartialFieldDict(BTreeMap<String, PartialFieldInfos>);

impl PartialFieldDict {

    /// Create an empty dictionnary
    pub fn new() -> Self {
        PartialFieldDict(BTreeMap::new())
    }

    /// Push Field info into dictionnary
    pub fn push(&mut self, group_type: &str, group_name: &str, info: PartialFieldInfo) -> usize {
        if let Some(infos) = self.0.get_mut(group_type) {
            if let Some(group) = infos.0.iter_mut().find(|e| e.0==group_name) {
                group.1.push(info);
            } else {
                infos.0.push((group_name.to_owned(), vec![info]));
            }
            infos.0.len() - 1
        } else {
            self.0.insert(
                group_type.to_owned(),
                PartialFieldInfos(vec![(group_name.to_owned(), vec![info])])
            );
            0
        }
    }

    /// Retrieve a partial field by group type
    pub fn get(&self, group_type: &str) -> Option<&PartialFieldInfos> {
        self.0.get(group_type)
    }

    /// List all keys of the dictionnary
    pub fn keys(&self) -> Vec<&str> {
        self.0.keys().map(|k| k.as_str()).collect()
    }
}

impl RifmuxInst {
    /// Create an a Rifmux instance from a rifmux defintion and group instances
    pub fn new(inst_name: String, rifmux: &Rifmux, groups: Vec<RifmuxGroupInst>) -> Self {
        RifmuxInst {
            inst_name,
            type_name: rifmux.name.clone(),
            addr_width: rifmux.addr_width,
            data_width: rifmux.data_width.value(),
            sw_clocking: rifmux.sw_clocking.clone(),
            interface: rifmux.interface.clone(),
            description: rifmux.description.clone(),
            generics: rifmux.generics.clone(),
            components: Vec::new(),
            top: rifmux.top.clone(),
            groups
        }
    }

    pub fn build(
        src: &RifGenSrc,
        inst_name: &str,
        rifmux: &Rifmux,
        top_params: &ParamValues,
        suffixes: &HashMap<String,SuffixInfo>,
        targets: SuffixTargets,
        intr_sfx: &InterruptSuffixes,
    ) -> Result<Self, String> {
        // let params = ParamValues::from_items(rifmux.parameters.items())?;
        // Only keep the inherited parameters declared by this rifmux (same filtering as RifInst::new)
        let mut params = ParamValues::new();
        for (k,v) in top_params.items().filter(|(k,_)| !k.contains('.') && rifmux.parameters.contains_key(*k)) {
            params.insert(k.to_owned(), *v);
        }
        params.compile(rifmux.parameters.items())?;
        // println!("[RifmuxInst] {} params = {:?}", rifmux.name, params.items().collect::<Vec<_>>());
        let groups = RifmuxGroupInst::from(&rifmux.groups, &params);
        let mut rm = RifmuxInst::new(inst_name.to_owned(), rifmux, groups);
        let mut inst_addr = InstAddr::new(0);
        for i in &rifmux.items {
            let mut optional = None;
            // When option is controlled by an enable signal, the enable signal is simply a field with the instance name in the rifs_en structure
            if i.optional.is_enable() {
                let name = i.name.strip_prefix("rif_").unwrap_or(&i.name).to_owned();
                optional = Some(ExprId::new_field_range("rifs_en".to_owned(), None, name, None).into());
            }
            else if let Some(e) = i.optional.expr() {
                match e.eval_with_gen(&params, &rifmux.generics)? {
                    ExprValue::Value(v) => if v==0 {continue;}
                    ExprValue::Range(name, _) => {
                        optional = Some(LogicExpr::generic_en(&name));
                    }
                }
            }
            // Check if instance is disabled by parameters
            if i.is_disabled(&params) {
                continue;
            }
            let access_en = rifmux.has_access_enable(i);
            let addr = inst_addr.updt(&i.addr, &params);
            if addr >= (1 << rifmux.addr_width) {
                return Err(format!("Address of {inst_name} = 0x{:0x} out of range ({}b)", addr, rifmux.addr_width));
            }
            // let mut i_params = ParamValues::new();
            let mut i_params = params.clone();
            // Overload of the form `<instance>.<path>` is forwarded to the instance with the remaining path,
            // so that deeper overloads (`<instance>.<sub-instance>.<param>`) reach the proper level
            for (k,v) in top_params.items() {
                if let Some(path) = k.strip_prefix(i.name.as_str()).and_then(|r| r.strip_prefix('.')) {
                    if path.is_empty() {
                        return Err("Malformed parameter overload".to_owned());
                    }
                    i_params.insert(path.to_owned(), *v);
                }
            }
            i_params.compile(i.parameters.items())?;
            match &i.rif_type {
                RifType::Rif(typename) => {
                    if let Some(rif_def) = src.get_rif(typename) {
                        let rif_suffix = suffixes.get(&i.name).or_else(||i.suffixes.get(""))
                            .map(|s| s.clone().with_targets(targets));
                        // if rif_suffix.is_some() {println!("Found Suffix {:?} for {}", rif_suffix, i.name);}
                        // if !i_params.is_empty() {println!("Parameter in sub-rif {}.{} = {}", rifmux.name, i.name, i_params);}
                        let inst = RifInst::new(&i.name, rif_def, &i_params, &src.rifs, i.description.clone(), rif_suffix, intr_sfx)?;
                        rm.components.push(CompInst::new_rif(inst, addr, &i.group, optional).with_access_en(access_en));
                    } else if let Some(rifmux) = src.get_rifmux(typename) {
                        // if !i_params.is_empty() {println!("Parameter in sub-rifmux {}.{} = {:?}", rifmux.name, i.name, i_params);}
                        let inst = RifmuxInst::build(src, &i.name, rifmux, &i_params, &i.suffixes, targets, intr_sfx)?;
                        rm.components.push(CompInst::new_mux(inst, addr, &i.group, optional).with_access_en(access_en));
                    } else {
                        return Err(format!("No RIF definition found for {typename} in {inst_name} ! Available RIFs are: {:?}", src.rifs.keys().collect::<Vec<&String>>()));
                    }
                }
                RifType::Ext(w) => {
                    let ext = RifExt { inst_name: i.name.clone(), addr_width: *w, data_width: rifmux.data_width.value(), description: i.description.clone() };
                    rm.components.push(CompInst::new_ext(ext, addr, &i.group, optional).with_access_en(access_en));
                }
            }
            rm.components.sort_unstable_by_key(|k| k.full_addr(&rm.groups));
        }
        Ok(rm)
    }

    /// Return type name without rif prefix/suffix
    pub fn type_name_short(&self) -> &str {
        self.type_name.strip_prefix("rif_")
            .unwrap_or_else(|| self.type_name.strip_suffix("_rif")
            .unwrap_or(self.type_name.as_str()))
    }
}

impl Comp {

    /// Compile the RIF definition into instances, with the default suffix targets
    pub fn compile(src: &RifGenSrc, suffixes: &HashMap<String, SuffixInfo>, params: &ParamValues) -> Result<Self, String> {
        Self::compile_with_targets(src, suffixes, SuffixTargets::default(), params)
    }

    /// Compile the RIF definition into instances.
    /// The suffix targets define on which artifacts the suffixes are applied (in addition to the flags of each suffix)
    pub fn compile_with_targets(src: &RifGenSrc, suffixes: &HashMap<String, SuffixInfo>, targets: SuffixTargets, params: &ParamValues) -> Result<Self, String> {
        Self::compile_with_cfg(src, suffixes, targets, &InterruptSuffixes::default(), params)
    }

    /// Compile the RIF definition into instances.
    /// In addition to the suffix targets, the interrupt suffixes define the names of the registers derived from an interrupt
    pub fn compile_with_cfg(
        src: &RifGenSrc,
        suffixes: &HashMap<String, SuffixInfo>,
        targets: SuffixTargets,
        intr_sfx: &InterruptSuffixes,
        params: &ParamValues
    ) -> Result<Self, String> {
        intr_sfx.validate()?;
        let r: Comp;
        match &src.top {
            RifGenTop::Rifmux(s) => {
                let Some(def) = src.get_rifmux(s) else {return Err(format!("Rifmux {s} not defined !"));} ;
                r = Comp::Rifmux(Box::new(RifmuxInst::build(src, s, def, params, suffixes, targets, intr_sfx)?));
            }
            RifGenTop::Rif(s) => {
                if let Some(rifdef) = src.rifs.get(s) {
                    let suffix = suffixes.get("").map(|s| s.clone().with_targets(targets));
                    r = Comp::Rif(Box::new(RifInst::new(s, rifdef, params, &src.rifs, rifdef.description.clone(), suffix, intr_sfx)?));
                } else {
                    return Err(format!("Rif {s} not defined !"));
                }
            }
            RifGenTop::None => {
                return Err("No top defined !".to_owned());
            }
        }
        Ok(r)
    }

    pub fn get_name(&self) -> &str {
        match self {
            Comp::Rifmux(r)   => &r.inst_name,
            Comp::Rif(r)      => &r.inst_name,
            Comp::External(r) => &r.inst_name,
        }
    }

    pub fn get_type(&self) -> &str {
        match self {
            Comp::Rifmux(r)   => &r.type_name,
            Comp::Rif(r)      => &r.type_name,
            Comp::External(_) => "Memory",
        }
    }

    pub fn get_addr_width(&self) -> u8 {
        match self {
            Comp::Rifmux(r)   => r.addr_width,
            Comp::Rif(r)      => r.addr_width,
            Comp::External(r) => r.addr_width,
        }
    }

    pub fn get_data_width(&self) -> u8 {
        match self {
            Comp::Rifmux(r)   => r.data_width,
            Comp::Rif(r)      => r.data_width,
            Comp::External(r) => r.data_width,
        }
    }

    pub fn get_desc_short(&self, is_public: bool) -> String {
        match self {
            Comp::Rifmux(r)   => r.description.get_short(is_public),
            Comp::Rif(r)      => r.description.get_short(is_public),
            Comp::External(r) => r.description.get_short(is_public),
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parser_expr::parse_expr;
    use crate::rifgen::GenericRange;

    /// Compile a default field with the given optional condition and return the instance
    fn field_inst(cond: &str, params: &[(&str, isize)], generics: &[(&str, GenericRange)]) -> Result<RifFieldInst, String> {
        let rifs = HashMap::new();
        let mut p = ParamValues::new();
        for (k, v) in params {
            p.insert(k.to_string(), *v);
        }
        let mut g = GenericValues::new();
        for (k, v) in generics {
            g.insert(k.to_string(), v.clone());
        }
        let info = RifsInfo::new(&rifs, p, g, Vec::new().into());
        let field = Field { name: "f".to_owned(), optional: parse_expr(cond).unwrap(), ..Default::default() };
        let mut next_lsb = 0;
        let inst = RifFieldInst::new(&field, InterruptRegKind::None, &mut next_lsb, &info, None, None, None)?;
        Ok(inst.unwrap())
    }

    fn gen_range(min: u16, default: u16, max: u16) -> GenericRange {
        GenericRange {min, default, max, desc: None}
    }

    #[test]
    fn optional_param() {
        let f = field_inst("$P", &[("P", 1)], &[]).unwrap();
        assert!(!f.is_disabled() && f.optional.is_none());
        let f = field_inst("$P", &[("P", 0)], &[]).unwrap();
        assert!(f.is_disabled() && f.optional.is_none());
        let f = field_inst("not $P", &[("P", 0)], &[]).unwrap();
        assert!(!f.is_disabled());
        let f = field_inst("$P < 16 * $E", &[("P", 8), ("E", 1)], &[]).unwrap();
        assert!(!f.is_disabled());
        assert!(field_inst("$UNKNOWN", &[], &[]).is_err());
    }

    #[test]
    fn optional_generic() {
        // Generic which can be 0: field condition depends on the generic
        let f = field_inst("$G", &[], &[("G", gen_range(0, 1, 1))]).unwrap();
        assert!(!f.is_disabled());
        assert_eq!(f.optional, Some("G".to_owned()));
        let f = field_inst("$G", &[], &[("G", gen_range(0, 2, 8))]).unwrap();
        assert_eq!(f.optional, Some("G".to_owned()));
        // Generic never 0: field always enabled
        let f = field_inst("$G", &[], &[("G", gen_range(1, 4, 4))]).unwrap();
        assert!(!f.is_disabled() && f.optional.is_none());
        // Generic always 0: field always disabled
        let f = field_inst("$G", &[], &[("G", gen_range(0, 0, 0))]).unwrap();
        assert!(f.is_disabled() && f.optional.is_none());
        // Parameter has priority over generic with the same name
        let f = field_inst("$G", &[("G", 0)], &[("G", gen_range(0, 1, 1))]).unwrap();
        assert!(f.is_disabled() && f.optional.is_none());
    }

    #[test]
    fn optional_generic_unsupported() {
        let g = [("G", gen_range(0, 1, 1)), ("H", gen_range(0, 1, 1))];
        // Generic can only be used alone
        assert!(field_inst("not $G", &[], &g).is_err());
        assert!(field_inst("$G + $H", &[], &g).is_err());
        assert!(field_inst("$G * 2", &[], &g).is_err());
    }

    // ---- Register array of instances, declared with curly bracket: `reg{N}` ----

    use crate::parser::parser_file::tests_parsing::{parse_rif, parse_rif_with};
    use crate::hdl::SignalDim;
    use crate::rifgen::{InstMode, OverrideIndex};

    /// Compile a parsed RIF and return the top RIF instance
    fn compile_src(src: &RifGenSrc) -> Result<RifInst, String> {
        match Comp::compile(src, &HashMap::new(), &ParamValues::new())? {
            Comp::Rif(r) => Ok(*r),
            _ => unreachable!("Top should be a RIF"),
        }
    }

    /// Parse and compile a RIF defined by the content of its page (registers and instances)
    fn compile_rif(name: &str, page: &str) -> Result<RifInst, String> {
        let src = parse_rif(name, page).map_err(|e| e.to_string())?;
        compile_src(&src)
    }

    /// Summary of the register instances of the first page: name, address, array index and register reset value
    fn reg_summary(r: &RifInst) -> Vec<(String, u64, String, u128)> {
        r.pages[0].regs.iter().map(|x| (x.reg_name.clone(), x.addr, x.array.to_string(), x.reset)).collect()
    }

    fn summary(name: &str, addr: u64, array: &str, reset: u128) -> (String, u64, String, u128) {
        (name.to_owned(), addr, array.to_owned(), reset)
    }

    /// Register array of 3 instances with a different reset value for field `fa`
    const CH: &str = "      - ch{3} : \"Channel $i\"\n        - fa = {1,2,3} 3:0 \"Field A of $i\"\n        - fb = 0xF 7:4 \"Field B\"\n";

    #[test]
    fn reg_inst_array_auto() {
        let r = compile_rif("ra_auto", &format!("{CH}    instances: auto\n")).unwrap();
        assert_eq!(reg_summary(&r), vec![
            summary("ch", 0, "0/3 (Inst)", 0xF1),
            summary("ch", 4, "1/3 (Inst)", 0xF2),
            summary("ch", 8, "2/3 (Inst)", 0xF3),
        ]);
        // Descriptions are interpolated with the register index
        let regs = &r.pages[0].regs;
        assert_eq!(regs[1].description.get_short(false), "Channel 1");
        assert_eq!(regs[2].fields[0].description.get_short(false), "Field A of 2");
        // Hardware is an array of structure: the fields are not folded
        assert_eq!(r.hw_regs.get(&"ch".to_owned()).unwrap().dim, SignalDim::Fixed(3));
        let fa = &r.reg_impl_defs.get(&"ch".to_owned()).unwrap().fields[0];
        assert_eq!((fa.width(), fa.array.value()), (4, 0));
    }

    #[test]
    fn reg_inst_array_reset_broadcast() {
        // A single reset value is used by all instances
        let r = compile_rif("ra_bcast", "      - ch{3} : \"Channel\"\n        - fa = 5 3:0 \"Field A\"\n    instances: auto\n").unwrap();
        assert_eq!(reg_summary(&r).iter().map(|s| s.3).collect::<Vec<_>>(), vec![5, 5, 5]);
    }

    #[test]
    fn reg_inst_array_reset_len() {
        // List length must match the array size
        let err = compile_rif("ra_len", "      - ch{3} : \"Channel\"\n        - fa = {1,2} 3:0 \"Field A\"\n    instances: auto\n")
            .err().expect("Reset list shorter than the array should fail");
        assert!(err.contains("fa") && err.contains('3') && err.contains('2'), "{err}");
        let err = compile_rif("ra_len", "      - ch{2} : \"Channel\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n    instances: auto\n")
            .err().expect("Reset list longer than the array should fail");
        assert!(err.contains("fa"), "{err}");
        // A single instance is not an array but still needs a matching list
        let err = compile_rif("ra_len", "      - ch{1} : \"Channel\"\n        - fa = {1,2} 3:0 \"Field A\"\n    instances: auto\n")
            .err().expect("Reset list on a single instance should fail");
        assert!(err.contains("fa"), "{err}");
        compile_rif("ra_len", "      - ch{1} : \"Channel\"\n        - fa = {7} 3:0 \"Field A\"\n    instances: auto\n").unwrap();
        // Size can be a parameter
        let page ="      - ch{$NB} : \"Channel\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n    instances: auto\n";
        let src = parse_rif_with("ra_param", "  parameters :\n    - NB = 3\n", page).unwrap();
        assert_eq!(reg_summary(&compile_src(&src).unwrap()).len(), 3);
        // A parameter value which does not match the reset list is an error
        let src = parse_rif_with("ra_param", "  parameters :\n    - NB = 4\n", page).unwrap();
        assert!(compile_src(&src).is_err());
    }

    #[test]
    fn reg_inst_array_group() {
        let a = "      - cha{3} : (ch) \"Channel control\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n";
        // Same array in all registers of the group
        let b = "      - chb{3} : (ch) \"Channel status\"\n        - fb = {4,5,6} 3:0 ro \"Field B\"\n";
        let r = compile_rif("ra_grp", &format!("{a}{b}    instances: auto\n")).unwrap();
        assert_eq!(reg_summary(&r).len(), 6);
        assert_eq!(r.hw_regs.get(&"ch".to_owned()).unwrap().dim, SignalDim::Fixed(3));
        let ch = r.reg_impl_defs.get(&"ch".to_owned()).unwrap();
        assert_eq!(ch.fields.iter().map(|f| (f.name.as_str(), f.array.value())).collect::<Vec<_>>(), vec![("fa", 0), ("fb", 0)]);
        // Different sizes, scalar register or square bracket array in the same group are rejected
        for other in [
            "      - chb{2} : (ch) \"Channel status\"\n        - fb = 4 3:0 ro \"Field B\"\n",
            "      - chb : (ch) \"Channel status\"\n        - fb = 4 3:0 ro \"Field B\"\n",
            "      - chb[3] : (ch) \"Channel status\"\n        - fb = 4 3:0 ro \"Field B\"\n",
        ] {
            let err = compile_rif("ra_grp_err", &format!("{a}{other}    instances: auto\n"))
                .err().unwrap_or_else(|| panic!("Group with mismatching array should fail:\n{other}"));
            assert!(err.contains("chb") && err.contains("ch"), "{err}");
        }
        // And the other way around: first register is a scalar
        let first = "      - chz : (ch) \"Channel\"\n        - fz = 4 3:0 ro \"Field Z\"\n";
        let err = compile_rif("ra_grp_err", &format!("{first}{a}    instances: auto\n"))
            .err().expect("Group mixing scalar register and array should fail");
        assert!(err.contains("cha"), "{err}");
    }

    #[test]
    fn reg_inst_array_unsupported() {
        // Partial field, field array split over registers and interrupt are rejected at compilation
        for regs in [
            "      - ch{3} : \"Channel\"\n        - fa = 0 3:0 \"A\"\n          partial 0\n",
            "      - ch{3} : \"Channel\"\n        - key[2] = 0 3:0 \"A\"\n          arrayPartial 2\n",
            "      - ch{3} : \"Channel\"\n        interrupt high w1clr\n        - ev = 0 0:0 \"Event\"\n",
        ] {
            let err = compile_rif("ra_unsupported", &format!("{regs}    instances: auto\n"))
                .err().unwrap_or_else(|| panic!("Should not compile:\n{regs}"));
            assert!(err.contains("ch") && err.contains("not supported"), "{err}");
        }
    }

    #[test]
    fn reg_inst_array_manual() {
        // Manual instance with the array defined by the register definition and an override on one instance
        let page = format!("{CH}    instances:\n      - ch\n        [1].fa.reset = 9\n");
        let r = compile_rif("ra_manual", &page).unwrap();
        assert_eq!(reg_summary(&r), vec![
            summary("ch", 0, "0/3 (Inst)", 0xF1),
            summary("ch", 4, "1/3 (Inst)", 0xF9),
            summary("ch", 8, "2/3 (Inst)", 0xF3),
        ]);
        // Array in both definition and instance is rejected
        let err = compile_rif("ra_both", &format!("{CH}    instances:\n      - ch[2]\n"))
            .err().expect("Array in definition and instance should fail");
        assert!(err.contains("ch") && err.contains("both"), "{err}");
    }

    #[test]
    fn reg_inst_array_same_as_instance_array() {
        // Array of instances in the definition gives the same result as an array in the instance with reset overrides
        let regs_def = format!("{CH}    instances: auto\n");
        let regs_inst = "      - ch : \"Channel $i\"\n        - fa = 0 3:0 \"Field A of $i\"\n        - fb = 0xF 7:4 \"Field B\"\n    instances:\n      - ch[3]\n        [0].fa.reset = 1\n        [1].fa.reset = 2\n        [2].fa.reset = 3\n";
        let r_def = compile_rif("ra_eq_def", &regs_def).unwrap();
        let r_inst = compile_rif("ra_eq_inst", regs_inst).unwrap();
        assert_eq!(reg_summary(&r_def), reg_summary(&r_inst));
        for (d, i) in r_def.pages[0].regs.iter().zip(r_inst.pages[0].regs.iter()) {
            assert_eq!(d.description.get_short(false), i.description.get_short(false));
            assert_eq!(d.group_name, i.group_name);
            assert_eq!(d.fields.len(), i.fields.len());
            for (fd, fi) in d.fields.iter().zip(i.fields.iter()) {
                assert_eq!((fd.lsb, fd.width(), &fd.reset), (fi.lsb, fi.width(), &fi.reset));
                assert_eq!(fd.description.get_short(false), fi.description.get_short(false));
            }
        }
        assert_eq!(r_def.hw_regs.get(&"ch".to_owned()).unwrap().dim, r_inst.hw_regs.get(&"ch".to_owned()).unwrap().dim);
    }

    /// Summary of the fields of a register instance: name and index in the field array
    fn field_summary(r: &RifRegInst) -> Vec<(String, u16)> {
        r.fields.iter().map(|f| (f.name(), f.array.idx())).collect()
    }

    #[test]
    fn reg_inst_array_field_array() {
        // Field array inside an array of register instances: same list of reset values for all instances
        let regs = "      - ch{3} : \"Channel $i\"\n        - en = {1,0,1} 0:0 \"Enable of channel $i\"\n        - key[2] = {1,2} 15:8 \"Key $i\"\n        - tap[2] = 7 27:24 \"Tap $i\"\n    instances: auto\n";
        let r = compile_rif("ra_farr", regs).unwrap();
        assert_eq!(reg_summary(&r), vec![
            summary("ch", 0, "0/3 (Inst)", 0x7702_0101),
            summary("ch", 4, "1/3 (Inst)", 0x7702_0100),
            summary("ch", 8, "2/3 (Inst)", 0x7702_0101),
        ]);
        // Field elements are numbered inside each register (and not over the whole array of registers)
        for (i, reg) in r.pages[0].regs.iter().enumerate() {
            assert_eq!(
                field_summary(reg),
                vec![("en".to_owned(), 0), ("key[0]".to_owned(), 0), ("key[1]".to_owned(), 1), ("tap[0]".to_owned(), 0), ("tap[1]".to_owned(), 1)],
                "register {i}"
            );
        }
        // Element index in the description
        assert_eq!(r.pages[0].regs[2].fields[2].description.get_short(false), "Key 1");
        // Hardware: array of structure, each containing the whole field array
        assert_eq!(r.hw_regs.get(&"ch".to_owned()).unwrap().dim, SignalDim::Fixed(3));
        let key = r.reg_impl_defs.get(&"ch".to_owned()).unwrap().fields.iter().find(|f| f.name == "key").unwrap();
        assert_eq!((key.width(), key.array.value()), (8, 2));
    }

    #[test]
    fn reg_inst_array_field_array_reset() {
        let compile = |reset: &str| compile_rif("ra_farr_rst", &format!("      - ch{{3}} : \"Channel\"\n        - key[2] = {reset} 15:8 \"Key $i\"\n    instances: auto\n"));
        let resets = |r: &RifInst| reg_summary(r).iter().map(|s| s.3).collect::<Vec<_>>();
        // One list of reset values per register instance
        assert_eq!(resets(&compile("{1,2,3,4,5,6}").unwrap()), vec![0x2_0100, 0x4_0300, 0x6_0500]);
        // Same list for all instances
        assert_eq!(resets(&compile("{1,2}").unwrap()), vec![0x2_0100; 3]);
        // Single value for all elements
        assert_eq!(resets(&compile("5").unwrap()), vec![0x5_0500; 3]);
        // Other number of values are rejected
        for list in ["{1,2,3}", "{1,2,3,4}", "{1,2,3,4,5,6,7}"] {
            let err = compile(list).err().unwrap_or_else(|| panic!("{list} should be rejected"));
            assert!(err.contains("key"), "{err}");
        }
    }

    #[test]
    fn reg_inst_array_field_array_same_as_instance_array() {
        // Same result as the register array declared in the instance, which must also number the field elements inside each register
        let regs_def = "      - ch{3} : \"Channel $i\"\n        - en = {1,0,1} 0:0 \"Enable of channel $i\"\n        - key[2] = {1,2} 15:8 \"Key $i\"\n    instances: auto\n";
        let regs_inst = "      - ch : \"Channel $i\"\n        - en = 1 0:0 \"Enable of channel $i\"\n        - key[2] = {1,2} 15:8 \"Key $i\"\n    instances:\n      - ch[3]\n        [1].en.reset = 0\n";
        let r_def = compile_rif("ra_farr_eq_def", regs_def).unwrap();
        let r_inst = compile_rif("ra_farr_eq_inst", regs_inst).unwrap();
        assert_eq!(reg_summary(&r_def), reg_summary(&r_inst));
        for (d, i) in r_def.pages[0].regs.iter().zip(r_inst.pages[0].regs.iter()) {
            assert_eq!(field_summary(d), field_summary(i));
            assert_eq!(
                d.fields.iter().map(|f| f.description.get_short(false)).collect::<Vec<_>>(),
                i.fields.iter().map(|f| f.description.get_short(false)).collect::<Vec<_>>()
            );
        }
        let key = r_inst.reg_impl_defs.get(&"ch".to_owned()).unwrap().fields.iter().find(|f| f.name == "key").unwrap();
        assert_eq!(key.array.value(), 2);
    }

    #[test]
    fn reg_inst_array_instance_field_description() {
        // `$i` in a field description is the index of the register when the array is declared in the instance
        let regs = "      - ch : \"Channel $i\"\n        - en = 0 0:0 \"Enable of channel $i\"\n    instances:\n      - ch[3]\n";
        let r = compile_rif("ra_inst_desc", regs).unwrap();
        assert_eq!(
            r.pages[0].regs.iter().map(|x| x.fields[0].description.get_short(false)).collect::<Vec<_>>(),
            vec!["Enable of channel 0", "Enable of channel 1", "Enable of channel 2"]
        );
        // The base description is not specific to an instance
        let regs = &r.pages[0].regs;
        assert_eq!(regs[0].fields[0].base_description, regs[2].fields[0].base_description);
    }

    #[test]
    fn reg_inst_array_description_formula() {
        // Formula in descriptions: `${...}` (and legacy `$(...)`), in register and field descriptions
        let regs = "      - ch{3} : \"Channel ${i+1}\"\n        - en = 0 0:0 \"Enable of $(i+1) / ${2*i+1}\"\n        - bad = 0 7:4 \"Bad ${i+ and $(i+ stay\"\n    instances: auto\n";
        let r = compile_rif("ra_formula", regs).unwrap();
        assert_eq!(
            r.pages[0].regs.iter().map(|x| x.description.get_short(false)).collect::<Vec<_>>(),
            vec!["Channel 1", "Channel 2", "Channel 3"]
        );
        assert_eq!(
            r.pages[0].regs.iter().map(|x| x.fields[0].description.get_short(false)).collect::<Vec<_>>(),
            vec!["Enable of 1 / 1", "Enable of 2 / 3", "Enable of 3 / 5"]
        );
        // Malformed equations are left unchanged (no panic)
        assert_eq!(r.pages[0].regs[0].fields[1].description.get_short(false), "Bad ${i+ and $(i+ stay");
    }

    #[test]
    fn description_no_dollar_formula() {
        use crate::rifgen::description::Description;
        let d = Description::from("A $i B ${i+1} C $(i) D $[]");
        assert_eq!(d.no_dollar().get(true), "A  B  C (i) D ");
    }

    #[test]
    fn reg_inst_array_convert_to_manual() {
        let mut src = parse_rif("ra_conv", &format!("      - single : \"Single\"\n        - fs = 1 3:0 \"Field\"\n{CH}    instances: auto\n")).unwrap();
        let r = compile_src(&src).unwrap();
        let rif = src.rifs.get_mut("ra_conv").unwrap();
        // The array is only declared by the definition: the converted instance has no array
        let rifs = HashMap::from([(rif.name.clone(), rif.clone())]);
        let insts = r.pages[0].convert_to_manual(&rif.pages[0], &rifs).unwrap();
        assert_eq!(insts.iter().map(|i| (i.inst_name.as_str(), i.array.is_empty())).collect::<Vec<_>>(), vec![("single", true), ("ch", true)]);
        rif.pages[0].instances = insts;
        rif.pages[0].inst_auto = InstMode::Manual;
        let r_manual = compile_src(&src).unwrap();
        assert_eq!(reg_summary(&r), reg_summary(&r_manual));
    }

    // ---- Override of reset value with a list of values ----

    /// Reset values of each field of every register instance: one list per register instance
    fn field_resets(r: &RifInst) -> Vec<Vec<(String, u128)>> {
        r.pages[0].regs.iter()
            .map(|reg| reg.fields.iter().map(|f| (f.name(), f.reset.to_u128(f.width() as u8))).collect())
            .collect()
    }

    /// Compile a page with a manual instance and the given override lines
    fn compile_ovr(regs: &str, inst: &str, ovr: &str) -> Result<Vec<Vec<(String, u128)>>, String> {
        let page = format!("{regs}    instances:\n      - {inst}\n{}", ovr.lines().map(|l| format!("        {l}\n")).collect::<String>());
        // Each call needs its own RIF name since tests run in parallel and the name gives the temporary file
        static NB_CALL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let name = format!("ovr{}", NB_CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        compile_rif(&name, &page).map(|r| field_resets(&r))
    }

    fn vals(v: &[(&str, u128)]) -> Vec<(String, u128)> {
        v.iter().map(|(n, x)| (n.to_string(), *x)).collect()
    }

    /// Register with a field array
    const FARR: &str = "      - r : \"R\"\n        - f[4] = 1 3:0 \"F $i\"\n";

    #[test]
    fn override_reset_field_array() {
        // Whole field array
        let r = compile_ovr(FARR, "r", "f.reset = {5,6,7,8}").unwrap();
        assert_eq!(r, vec![vals(&[("f[0]", 5), ("f[1]", 6), ("f[2]", 7), ("f[3]", 8)])]);
        // A single value is used by all elements
        let r = compile_ovr(FARR, "r", "f.reset = 5").unwrap();
        assert_eq!(r, vec![vals(&[("f[0]", 5), ("f[1]", 5), ("f[2]", 5), ("f[3]", 5)])]);
        // Explicit elements
        let r = compile_ovr(FARR, "r", "f[1,2].reset = 7").unwrap();
        assert_eq!(r, vec![vals(&[("f[0]", 1), ("f[1]", 7), ("f[2]", 7), ("f[3]", 1)])]);
        // Hexadecimal values
        let r = compile_ovr(FARR, "r", "f.reset = {0x2,3,4,0xF}").unwrap();
        assert_eq!(r, vec![vals(&[("f[0]", 2), ("f[1]", 3), ("f[2]", 4), ("f[3]", 15)])]);
        // Wrong number of values
        for list in ["{1,2}", "{1,2,3,4,5}"] {
            let err = compile_ovr(FARR, "r", &format!("f.reset = {list}")).err().expect("Wrong list length should fail");
            assert!(err.contains('f') && err.contains("expected 1 or 4"), "{err}");
        }
    }

    #[test]
    fn override_reset_field_array_in_register_array() {
        // Instance array: the list is shared by all registers, or has one sub-list per register
        let r = compile_ovr(FARR, "r[2]", "f.reset = {5,6,7,8}").unwrap();
        assert_eq!(r, vec![vals(&[("f[0]", 5), ("f[1]", 6), ("f[2]", 7), ("f[3]", 8)]); 2]);
        let r = compile_ovr(FARR, "r[2]", "f.reset = {1,2,3,4,5,6,7,8}").unwrap();
        assert_eq!(r, vec![
            vals(&[("f[0]", 1), ("f[1]", 2), ("f[2]", 3), ("f[3]", 4)]),
            vals(&[("f[0]", 5), ("f[1]", 6), ("f[2]", 7), ("f[3]", 8)]),
        ]);
        let err = compile_ovr(FARR, "r[2]", "f.reset = {1,2,3,4,5}").err().expect("Wrong list length should fail");
        assert!(err.contains("expected 1 or 4 or 8"), "{err}");
        // Only one register of the array
        let r = compile_ovr(FARR, "r[2]", "[1].f.reset = {5,6,7,8}").unwrap();
        assert_eq!(r, vec![
            vals(&[("f[0]", 1), ("f[1]", 1), ("f[2]", 1), ("f[3]", 1)]),
            vals(&[("f[0]", 5), ("f[1]", 6), ("f[2]", 7), ("f[3]", 8)]),
        ]);
    }

    #[test]
    fn override_reset_element_rejects_list() {
        // A list of values on explicit elements of a field array is rejected by the parser
        for list in ["f[1].reset = {1,2}", "f[1,2].reset = {1,2}", "f[1].disable = {1,2}"] {
            let err = compile_ovr(FARR, "r", list).err().unwrap_or_else(|| panic!("Should be rejected: {list}"));
            assert!(err.contains("cannot be used on the element"), "{err}");
        }
        // Same rule directly on the override index, including when combined with a register index
        let mut inst: RegInst = ("r", ExprTokens::new(0), None, None, None).into();
        let mut idx = OverrideIndex::default();
        idx.set_reg_list(vec![0]);
        idx.set_field_list("f".to_owned(), vec![1]);
        assert!(inst.set_reset(&idx, vec![ResetValP::Unsigned(1), ResetValP::Unsigned(2)]).is_err());
        assert!(inst.set_reset(&idx, vec![ResetValP::Unsigned(1)]).is_ok());
        // Whole field array (of one register)
        idx.set_reg_list(vec![0]);
        idx.set_field_name("f".to_owned());
        assert!(inst.set_reset(&idx, vec![ResetValP::Unsigned(1), ResetValP::Unsigned(2)]).is_ok());
    }

    /// Array of register instances, with a scalar field and a field array
    const CH3: &str = "      - c{3} : \"C\"\n        - g = {1,2,3} 3:0 \"G\"\n        - t[2] = {1,2} 15:8 \"T $i\"\n";

    #[test]
    fn override_reset_scalar_field_in_register_array() {
        // One value per register instance, for all instances
        let r = compile_ovr(CH3, "c", "g.reset = {7,8,9}").unwrap();
        assert_eq!(r.iter().map(|f| f[0].1).collect::<Vec<_>>(), vec![7, 8, 9]);
        // Same with an array defined in the instance
        let regs = "      - r : \"R\"\n        - g = 0 3:0 \"G\"\n";
        let r = compile_ovr(regs, "r[3]", "g.reset = {7,8,9}").unwrap();
        assert_eq!(r.iter().map(|f| f[0].1).collect::<Vec<_>>(), vec![7, 8, 9]);
        // A register override has priority over the list for all registers
        let r = compile_ovr(CH3, "c", "g.reset = {7,8,9}\n[1].g.reset = 4").unwrap();
        assert_eq!(r.iter().map(|f| f[0].1).collect::<Vec<_>>(), vec![7, 4, 9]);
        // A single value is used by all registers
        let r = compile_ovr(CH3, "c", "g.reset = 5").unwrap();
        assert_eq!(r.iter().map(|f| f[0].1).collect::<Vec<_>>(), vec![5, 5, 5]);
        // The number of values must be the register array size
        let err = compile_ovr(CH3, "c", "g.reset = {7,8}").err().expect("Wrong list length should fail");
        assert!(err.contains("2 reset values") && err.contains("expected 1 or 3"), "{err}");
        // List is not allowed on a scalar field in a register which is not an array
        let regs = "      - r : \"R\"\n        - g = 0 3:0 \"G\"\n";
        let err = compile_ovr(regs, "r", "g.reset = {7,8}").err().expect("List on a scalar field should fail");
        assert!(err.contains("not an array"), "{err}");
        // Nor on the wider field of a register array folded into the fields
        let regs = "      - r[3] : \"R\"\n        - g = 0 3:0 \"G\"\n";
        let err = compile_ovr(regs, "r", "g.reset = {7,8,9}").err().expect("List on a folded scalar field should fail");
        assert!(err.contains("not an array"), "{err}");
    }

    #[test]
    fn override_reset_field_array_in_register_array_def() {
        // Same list for all registers
        let r = compile_ovr(CH3, "c", "t.reset = {5,6}").unwrap();
        assert!(r.iter().all(|f| f[1].1 == 5 && f[2].1 == 6), "{r:?}");
        // One sub-list per register
        let r = compile_ovr(CH3, "c", "t.reset = {1,2,3,4,5,6}").unwrap();
        assert_eq!(r.iter().map(|f| (f[1].1, f[2].1)).collect::<Vec<_>>(), vec![(1, 2), (3, 4), (5, 6)]);
        // Scalar field is untouched
        assert_eq!(r.iter().map(|f| f[0].1).collect::<Vec<_>>(), vec![1, 2, 3]);
        // Single register
        let r = compile_ovr(CH3, "c", "[1].t.reset = {5,6}").unwrap();
        assert_eq!(r.iter().map(|f| (f[1].1, f[2].1)).collect::<Vec<_>>(), vec![(1, 2), (5, 6), (1, 2)]);
        // Wrong size
        let err = compile_ovr(CH3, "c", "t.reset = {1,2,3}").err().expect("Wrong list length should fail");
        assert!(err.contains("expected 1 or 2 or 6"), "{err}");
    }

    #[test]
    fn override_reset_folded_field_array() {
        // Field array spread over a register array folded into the fields: one value per element (or one list per register)
        let regs = "      - k[3] : \"K\"\n        - a[1] = {1,2,3} 7:0 \"A $i\"\n";
        let r = compile_ovr(regs, "k", "a.reset = {7,8,9}").unwrap();
        assert_eq!(r, vec![vals(&[("a[0]", 7)]), vals(&[("a[1]", 8)]), vals(&[("a[2]", 9)])]);
        let err = compile_ovr(regs, "k", "a.reset = {7,8}").err().expect("Wrong list length should fail");
        assert!(err.contains("expected 1 or 3"), "{err}");
        let regs = "      - k[2] : \"K\"\n        - a[2] = {1,2,3,4} 7:0 \"A $i\"\n";
        let r = compile_ovr(regs, "k", "a.reset = {7,8}").unwrap();
        assert_eq!(r, vec![vals(&[("a[0]", 7), ("a[1]", 8)]), vals(&[("a[2]", 7), ("a[3]", 8)])]);
        let r = compile_ovr(regs, "k", "a.reset = {5,6,7,8}").unwrap();
        assert_eq!(r, vec![vals(&[("a[0]", 5), ("a[1]", 6)]), vals(&[("a[2]", 7), ("a[3]", 8)])]);
    }

    #[test]
    fn interrupt_derived_inherit_field_visibility() {
        use crate::rifgen::Visibility;
        let regs = "      - irq : \"Interrupt\"\n        interrupt rising w1clr enable=0xF mask=0xF pending\n\
                    \x20       - a = 0 0:0 \"A\"\n        - b = 0 1:1 \"B\"\n        - c = 0 2:2 \"C\"\n        - d = 0 3:3 \"D\"\n        - e = 0 4:4 \"E\"\n";
        // Manual instances: only the base register has an override, with an explicit override on one enable field
        let page = format!("{regs}    instances:\n      - irq\n        a.hidden\n        b.reserved\n        c.disable 0\n        d.hidden\n\
                    \x20     - irq_en\n        d.reserved\n      - irq_mask\n      - irq_pending\n");
        let r = compile_rif("intr_inherit", &page).unwrap();
        let vis = |reg: &str, field: &str| {
            let reg = r.pages[0].regs.iter().find(|x| x.reg_name == reg).unwrap_or_else(|| panic!("Missing register {reg}"));
            reg.fields.iter().find(|f| f.name == field).unwrap_or_else(|| panic!("Missing field {field}")).visibility
        };
        for reg in ["irq", "irq_mask", "irq_pending"] {
            assert_eq!(vis(reg, "a"), Visibility::Hidden, "{reg}.a");
            assert_eq!(vis(reg, "b"), Visibility::Reserved, "{reg}.b");
            assert_eq!(vis(reg, "c"), Visibility::Disabled, "{reg}.c");
            assert_eq!(vis(reg, "e"), Visibility::Full, "{reg}.e");
        }
        // Visibility defined on the derived register itself takes precedence over the inherited one
        assert_eq!(vis("irq_en", "a"), Visibility::Hidden);
        assert_eq!(vis("irq_en", "d"), Visibility::Reserved);
        assert_eq!(vis("irq_mask", "d"), Visibility::Hidden);
    }

    #[test]
    fn override_whole_field_applies_to_all_elements() {
        // The other properties of a field array override also apply to all elements
        let r = compile_rif("ovr_all_dis", &format!("{FARR}    instances:\n      - r\n        f.disable = {{1,2,3,4}}\n")).unwrap();
        assert!(r.pages[0].regs[0].fields.iter().all(|f| f.is_disabled()));
        assert_eq!(field_resets(&r), vec![vals(&[("f[0]", 1), ("f[1]", 2), ("f[2]", 3), ("f[3]", 4)])]);
        let r = compile_rif("ovr_all_desc", &format!("{FARR}    instances:\n      - r\n        f.description Tap $i\n")).unwrap();
        let descs: Vec<_> = r.pages[0].regs[0].fields.iter().map(|f| f.description.get_short(false)).collect();
        assert_eq!(descs, vec!["Tap 0", "Tap 1", "Tap 2", "Tap 3"]);
    }

    #[test]
    fn override_reset_to_rif() {
        use crate::rifgen::{FieldOverride, FieldOverrideProp, reset_list_to_rif};
        let one = vec![ResetValP::Unsigned(5)];
        let many = vec![ResetValP::Unsigned(1), ResetValP::Signed(-2), ResetValP::Unsigned(0x10)];
        assert_eq!(reset_list_to_rif(&one), "5");
        assert_eq!(reset_list_to_rif(&many), "{1,-2,0x10}");
        let mut ovr = FieldOverride::default();
        ovr.reset = ResetValOverride::Reset(many);
        assert_eq!(
            ovr.fmt_prop("f", FieldOverrideProp::Reset, "  ", &ResetValP::Unsigned(0)),
            Some("  f.reset = {1,-2,0x10}".to_owned())
        );
        ovr.reset = ResetValOverride::Reset(one);
        assert_eq!(
            ovr.fmt_prop("f", FieldOverrideProp::Reset, "", &ResetValP::Unsigned(0)),
            Some("f.reset = 5".to_owned())
        );
    }
}
