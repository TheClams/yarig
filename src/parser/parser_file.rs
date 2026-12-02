use std::collections::{HashMap, HashSet};
use std::env::current_dir;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_derive::Deserialize;
use winnow::Parser;

use crate::error::{RifError, RifErrorKind, ERROR_CONTEXT};
use crate::parser::parser_expr::{ParamValues, parse_expr};
use crate::parser::{
    bool_or_default, clk_en, enum_kind, generic_def, intr_desc, is_hidden, limit_def, password_info, path_val, reg_incl_or_decl, reg_inst_array_properties, reg_inst_properties, reg_pulse_info, rif_inst_optional_en, rif_inst_suffix, rifmux_group, rifmux_map, val_isize, val_u16
};
use crate::rifgen::{
    Access, AddressOffset, ClockingInfo, Context, DataWidth, DescBlockKind, EnumDef, EnumKind, ExternalKind,
    Field, FieldHwKind, FieldOverrideProp, FieldPos, FieldProp, FieldSwKind, GenericValues, InstMode, Interface, InterruptClr, InterruptInfo, InterruptInfoField, ItemOptional,
    Lock, OverrideIndex, RegDef, RegDefOrIncl, RegInst, RegOverrideProp, RegProp, RegPulseKind,
    RegArrayKind, Rif, RifOutputs, RifPage, RifProp, RifType, Rifmux, RifmuxItem, RifmuxTop, Visibility, Width
};
use crate::hdl::LogicExpr;

use super::{
    comment, counter_def, decl_top, desc, enum_entry, field_decl, field_acc, field_interrupt,
    field_properties, identifier, identifier_last, indentation, is_auto, key_val,
    opt_signal_or_expr, page_properties, pulse_kind, reg_decl, reg_inst,
    reg_inst_field_properties, reg_interrupt, reg_properties_or_item, reset_def, reset_val_list,
    rif_inst, rif_inst_properties, rif_properties_or_item, rifmux_group_properties, rifmux_properties,
    val_intf, val_u64, val_u8, vec_id
};

#[derive(Clone, Debug, PartialEq, Default)]
pub enum RifGenTop {#[default]
    None,
    Rifmux(String),
    Rif(String),
}

#[derive(Debug)]
/// Source RIF Generator (result of parsing)
pub struct RifGenSrc {
    /// Top level
    pub top: RifGenTop,
    /// Dictionary of all rif definitions parsed
    pub rifs: HashMap<String, Rif>,
    /// Dictionary of all rifmux parsed
    pub rifmux: HashMap<String, Rifmux>,
    /// Path of each rif/rifmux
    pub paths: HashMap<String, PathBuf>,
    // Internal state used for parsgin
    last_hidden: bool,
    last_data_width: DataWidth,
    last_obj: String,
    last_group: String,
    // (sw_reset_idx, hw_reset_idx): incremented each time a reset is set on the current object
    rst_idx: (usize, usize),
}

#[derive(Deserialize, Debug, Clone, Copy)]
pub struct RsvdKeywordSel {
    /// Prevent use of a list of SystemVerilog Keyword
    pub sv: bool,
    /// Prevent use of a list of VHDL Keyword
    pub vhdl: bool,
    /// Generate an error if a field matches a reserved keyword.
    /// Otherwise simply generate a warning and prefix name with underscore
    pub error: bool,
}

impl Default for RsvdKeywordSel {
    fn default() -> Self {
        RsvdKeywordSel {sv: true, vhdl: false, error: true}
    }
}

#[derive(Debug, Clone)]
pub struct ParserCfg {
    pub rsvd_kw: Vec<&'static str>,
    pub rsvd_err: bool,
    pub auto_legacy: bool,
}

impl ParserCfg {
    pub fn new(rsvd_sel: RsvdKeywordSel, auto_legacy: bool) -> Self {
        let mut rsvd_kw = Vec::new();
        if rsvd_sel.sv {
            rsvd_kw.extend(["logic", "signed", "wire", "reg", "buf","event", "soft", "break", "module", "process", "type", "priority", "disable", "longint", "int", "release", "repeat", "if", "always", "default"]);
        }
        if rsvd_sel.vhdl {
            rsvd_kw.extend(["array", "buffer", "map", "out", "in", "on","generic", "block", "type", "rem", "if"]);
        }
        Self {
            rsvd_kw, rsvd_err: rsvd_sel.error, auto_legacy
        }
    }
}

fn read_lines<P>(filename: P) -> io::Result<io::Lines<BufReader<File>>>
where
    P: AsRef<Path>,
{
    let file = File::open(filename)?;
    Ok(BufReader::new(file).lines())
}


type ContextStack = Vec<(Context, usize)>;

impl Default for RifGenSrc {
    fn default() -> Self {
        Self::new()
    }
}

impl RifGenSrc {
    pub fn new() -> RifGenSrc {
        RifGenSrc {
            top: RifGenTop::None,
            rifs: HashMap::new(),
            rifmux: HashMap::new(),
            paths: HashMap::new(),
            last_hidden: false,
            last_data_width: DataWidth::default(),
            last_obj: "".to_owned(),
            last_group: "".to_owned(),
            rst_idx: (0, 0),
        }
    }

    /// Generate a source object from a file
    /// the includes path are used to find and parse any included/referenced RIF
    /// The configuration contains list of reserved keywords and how they should be handled, as well as as setting such as auto-legacy
    pub fn from_file<P>(filename: P, includes: &[String], cfg: &ParserCfg) -> Result<RifGenSrc, RifError>
    where
        P: AsRef<Path>,
    {
        let mut src = RifGenSrc::new();
        let mut refs = src.parse_file(&filename, cfg)?;
        if !refs.is_empty() {
            // find all rifs file in current directory and import directories
            let mut inc_paths = Vec::new();
            let full_path = filename.as_ref().canonicalize()?;
            if let Some(cwd) = full_path.parent() {
                inc_paths.push(cwd.to_owned());
            }
            inc_paths.extend(includes.iter().map(|p| p.into()));
            let mut flist: HashMap<String, PathBuf> = HashMap::new();
            for path in inc_paths.iter() {
                flist.extend(scan_rif_dir(path));
            };
            let mut ref_done = false;
            while !ref_done {
                // print!(" , Files = {:#?} ", flist);
                let mut refs_next: HashSet<String> = HashSet::new();
                for r in refs.iter() {
                    if let Some(rif_file) = flist.get(remove_rif(r)) {
                        // println!("  Parsing referenced {:?}", rif_file);
                        refs_next.extend(src.parse_file(rif_file, cfg)?);
                    }
                }
                // print!(" => New refs = {:?} ", refs_next);
                refs = refs_next;
                ref_done = refs.is_empty();
            }
        }
        Ok(src)
    }

    /// Parse content of a RIF file, returning a list of included/reference RIF
    pub fn parse_file<P>(&mut self, filename: P, cfg: &ParserCfg) -> Result<HashSet<String>, RifError>
    where
        P: AsRef<Path>,
    {
        let mut refs = HashSet::new();
        if let Some(file_path) = filename.as_ref().file_name() {
            err_set_name!(file_path.to_string_lossy().to_string());
        }
        let filedir : PathBuf = filename.as_ref()
            .parent()
            .expect("Filename should have a parent")
            .to_path_buf();
        let filedir = if filedir.as_os_str().is_empty() {current_dir()?} else {filedir.canonicalize()?};
        let mut lines = read_lines(filename)?;
        // The group is only cleared when its context is popped, which does not happen at end of file:
        // reset it so a group left open by the previous file does not leak into this one
        self.last_group.clear();
        let mut context_stack: ContextStack = vec![(Context::Top, 0)];
        let mut line_num = 0;
        let mut group_line = 0; // Line of the current rifmux group header (used to report empty groups)
        let mut desc_lvl = 0;
        let mut block_start_line: Option<usize> = None; // Start line of a block like description (used for source tracking info)
        let mut last_enum : Option<String> = None;
        let mut ovr_idx = OverrideIndex::default();
        let empty_params   = ParamValues::new();
        let empty_generics = GenericValues::new();
        while let Some(Ok(l)) = lines.next() {
            let mut l = l.as_str();
            line_num += 1;
            // Skip comment line
            if comment(l).is_ok() {
                continue;
            }
            if l.is_empty() {
                continue;
            }
            // Check indentation level To update the context
            let ilvl = indentation(&mut l)?;
            while ilvl < context_stack.last().expect("Context Stack Empty").1 {
                if let Some(cntxt) = context_stack.pop() {
                    match cntxt.0 {
                        // Clear the group name when popping the context
                        // Warn if the group has no element assigned to it (its items are probably not indented under the group)
                        Context::RifmuxGroup => {
                            let group_name = std::mem::take(&mut self.last_group);
                            let rifmux = self.last_rifmux();
                            if !group_name.is_empty() && !rifmux.items.iter().any(|i| i.group == group_name) {
                                eprintln!("[WARNING] Group {group_name} of {} has no element (line {group_line}): items must be indented under the group", rifmux.name);
                            }
                        }
                        // Once a register has been declared and it has write access from hardware, check if the name is a reserved keyword
                        Context::RegDecl => {
                            let is_hw_wr = self.last_reg().fields.iter().any(|f| f.hw_acc.is_writable());
                            if is_hw_wr {
                                let name = self.last_reg().name.as_str();
                                if cfg.rsvd_kw.contains(&name) {
                                    return Err(RifError::keyword(name));
                                }
                            }
                        }
                        // Commit the just-finished block's range to its owning node.
                        Context::Description => {
                            if let Some(start) = block_start_line.take() {
                                let block_range = (start, line_num-1);
                                let hidden = self.last_hidden;
                                let key = if hidden { DescBlockKind::Private } else { DescBlockKind::Public };
                                match context_stack.last().map(|c| &c.0) {
                                    Some(Context::RegDecl) => { self.last_reg_mut().src.desc_blocks.insert(key, block_range); }
                                    Some(Context::Field) => { self.last_field_mut().src.desc_blocks.insert(key, block_range); }
                                    Some(Context::RegInst) => {
                                        if ovr_idx.field_name().is_some() {
                                            self.last_reg_inst().stamp_field_desc_block(&ovr_idx, key, block_range);
                                        } else {
                                            self.last_reg_inst().stamp_desc_block(&ovr_idx, key, block_range);
                                        }
                                    }
                                    Some(Context::Rif) => { self.last_rif_mut().src.desc_blocks.insert(key, block_range); }
                                    _ => {}
                                }
                            }
                        }
                        // Same range-commit as `Context::Description` above, but for the primary interrupt's own `{enable,mask,pending}.description:` blocks
                        Context::DescIntrEnable => {
                            if let Some(start) = block_start_line.take() {
                                let block_range = (start, line_num-1);
                                match context_stack.last().map(|c| &c.0) {
                                    Some(Context::RegDecl) => { self.last_reg_mut().src.desc_blocks.insert(DescBlockKind::IntrEnable, block_range); }
                                    Some(Context::Field)   => { self.last_field_mut().src.desc_blocks.insert(DescBlockKind::IntrEnable, block_range); }
                                    _ => {}
                                }
                            }
                        }
                        Context::DescIntrMask => {
                            if let Some(start) = block_start_line.take() {
                                let block_range = (start, line_num-1);
                                match context_stack.last().map(|c| &c.0) {
                                    Some(Context::RegDecl) => { self.last_reg_mut().src.desc_blocks.insert(DescBlockKind::IntrMask, block_range); }
                                    Some(Context::Field)   => { self.last_field_mut().src.desc_blocks.insert(DescBlockKind::IntrMask, block_range); }
                                    _ => {}
                                }
                            }
                        }
                        Context::DescIntrPending => {
                            if let Some(start) = block_start_line.take() {
                                let block_range = (start, line_num-1);
                                match context_stack.last().map(|c| &c.0) {
                                    Some(Context::RegDecl) => { self.last_reg_mut().src.desc_blocks.insert(DescBlockKind::IntrPending, block_range); }
                                    Some(Context::Field)   => { self.last_field_mut().src.desc_blocks.insert(DescBlockKind::IntrPending, block_range); }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            let cntxt = context_stack.last().expect("Context Stack Empty !");
            err_set_context!(line_num, cntxt.0.to_owned());
            // Call parsers based on context
            match cntxt.0 {
                // Parse Top level declaration: either Rif or Rifmux
                Context::Top => match decl_top(&mut l)? {
                    (Context::Rif, name) => {
                        if self.top == RifGenTop::None {
                            self.top = RifGenTop::Rif(name.to_owned());
                        }
                        self.last_obj = name.to_owned();
                        self.rst_idx = (0, 0);
                        let mut rif = Rif::new(name);
                        rif.src.decl_line = Some(line_num);
                        self.rifs.insert(name.to_owned(), rif);
                        self.paths.insert(remove_rif(name).to_owned(), filedir.clone());
                        self.last_data_width = DataWidth::default();
                        context_stack.push((Context::Rif, ilvl));
                    }
                    (Context::Rifmux, name) => {
                        if self.top == RifGenTop::None {
                            self.top = RifGenTop::Rifmux(name.to_owned());
                        }
                        self.last_obj = name.to_owned();
                        self.rst_idx = (0, 0);
                        let rifmux = Rifmux::new(name);
                        self.rifmux.insert(name.to_owned(), rifmux);
                        self.paths.insert(remove_rif(name).to_owned(), filedir.clone());
                        self.last_data_width = DataWidth::default();
                        context_stack.push((Context::Rifmux, ilvl));
                    }
                    (info, _) => {
                        return Err(RifError::unsupported(info, l));
                    }
                },
                // Parse properties of RIF
                Context::Rif => {
                    let info = rif_properties_or_item(&mut l)?;
                    match info {
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            let hidden = self.last_hidden;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                self.last_rif_mut().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                            desc_lvl = 0;
                        }
                        Context::Parameters => {
                            self.last_rif_mut().src.params_header_line = Some(line_num);
                            context_stack.push((Context::Parameters, ilvl + 1));
                        }
                        Context::Info => context_stack.push((Context::Info, ilvl + 1)),
                        Context::Interface => {
                            let intf = val_intf(&mut l)?;
                            let no_sw_clk = self.last_rif().sw_clocking.is_empty();
                            if no_sw_clk {
                                let sw_clocking = if intf == Interface::Apb {
                                    ClockingInfo::new_apb()
                                } else {ClockingInfo::default()};
                                self.last_rif_mut().sw_clocking.push(sw_clocking);
                            }
                            self.last_rif_mut().interface = intf;
                            self.last_rif_mut().src.prop_lines.insert(RifProp::Interface, line_num);
                        }
                        Context::AddrWidth => {
                            self.last_rif_mut().addr_width = val_u8(&mut l)?;
                            self.last_rif_mut().src.prop_lines.insert(RifProp::AddrWidth, line_num);
                        }
                        Context::DataWidth => {
                            let w = val_u8(&mut l)?.try_into()?;
                            self.last_rif_mut().data_width = w;
                            self.last_data_width = w;
                            self.last_rif_mut().src.prop_lines.insert(RifProp::DataWidth, line_num);
                        }
                        Context::SwClock => {
                            self.last_rif_mut().set_sw_clk(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::SwClock, line_num);
                        }
                        Context::SwReset => {
                            let idx = self.rst_idx.0;
                            self.last_rif_mut().set_sw_rst(idx, reset_def(l)?);
                            self.rst_idx.0 += 1;
                            if let Some(sw) = self.last_rif_mut().sw_clocking.get_mut(idx) {
                                sw.rst.src.decl_line = Some(line_num);
                            }
                        }
                        Context::SwClkEn => {
                            self.last_rif_mut().set_sw_clken(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::SwClkEn, line_num);
                        }
                        Context::SwClear => {
                            self.last_rif_mut().set_sw_clear(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::SwClear, line_num);
                        }
                        Context::HwClock => {
                            self.last_rif_mut().set_hw_clk(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::HwClock, line_num);
                        }
                        Context::HwClkEn => {
                            self.last_rif_mut().set_hw_clken(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::HwClkEn, line_num);
                        }
                        Context::HwReset => {
                            let idx = self.rst_idx.1;
                            self.last_rif_mut().set_hw_rst(idx, reset_def(l)?);
                            self.rst_idx.1 += 1;
                            if let Some(hw) = self.last_rif_mut().hw_clocking.get_mut(idx) {
                                hw.rst.src.decl_line = Some(line_num);
                            }
                        }
                        Context::HwClear => {
                            self.last_rif_mut().set_hw_clear(vec_id(l)?);
                            self.last_rif_mut().src.prop_lines.insert(RifProp::HwClear, line_num);
                        }
                        Context::SuffixPkg => {
                            self.last_rif_mut().suffix_pkg = bool_or_default(l, false)?;
                            self.last_rif_mut().src.prop_lines.insert(RifProp::SuffixPkg, line_num);
                        }
                        Context::Outputs => {
                            self.last_rif_mut().outputs = RifOutputs::parse(l).map_err(|e| RifError::generic(&e))?;
                            self.last_rif_mut().src.prop_lines.insert(RifProp::Outputs, line_num);
                        }
                        Context::Generics => {
                            self.last_rif_mut().src.generics_header_line = Some(line_num);
                            context_stack.push((Context::Generics, ilvl + 1));
                        }
                        Context::Item(name) => {
                            self.last_rif_mut().pages.push(RifPage::new(name));
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_page_mut().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Page, ilvl + 1));
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                Context::Parameters => {
                    let prev_cntxt = context_stack.get(context_stack.len() - 2);
                    let (k,v) =
                        if matches!(prev_cntxt, Some((Context::RifInst, _))) {path_val(l)}
                        else {key_val(l)}
                    ?;
                    let expr = parse_expr(v)?;
                    match prev_cntxt {
                        Some((Context::Rifmux, _))  => {
                            let last_rifmux = self.last_rifmux();
                            if last_rifmux.generics.contains_key(k) {
                                return Err(RifError::duplicated(Context::Parameters, k));
                            }
                            last_rifmux.add_param(k,expr);
                        }
                        Some((Context::Rif, _))     => {
                            let last_rif = self.last_rif_mut();
                            if last_rif.generics.contains_key(k) {
                                return Err(RifError::duplicated(Context::Parameters, k));
                            }
                            last_rif.add_param(k,expr);
                            last_rif.src.param_lines.insert(k.to_owned(), line_num);
                        }
                        Some((Context::RifInst, _)) => self.last_rif_inst().add_param(k,expr),
                        _ => unreachable!(), // Should never fail
                    }
                }
                Context::Generics => {
                    let gen_def = generic_def(l)?;
                    let prev_cntxt = context_stack.get(context_stack.len() - 2);
                    match prev_cntxt {
                        Some((Context::Rifmux, _)) => {
                            let last_rifmux = self.last_rifmux();
                            if last_rifmux.parameters.contains_key(gen_def.0) {
                                return Err(RifError::duplicated(Context::Generics, gen_def.0));
                            }
                            last_rifmux.add_generic(gen_def);
                        }
                        Some((Context::Rif, _)) => {
                            let last_rif = self.last_rif_mut();
                            if last_rif.parameters.contains_key(gen_def.0) {
                                return Err(RifError::duplicated(Context::Generics, gen_def.0));
                            }
                            let gen_name = gen_def.0.to_owned();
                            last_rif.add_generic(gen_def);
                            last_rif.src.generic_lines.insert(gen_name, line_num);
                        }
                        _ => unreachable!(), // Should never fail
                    }
                },
                // Parse page properties: register definition or instance
                Context::Page => {
                    let info = page_properties(&mut l)?;
                    match info {
                        Context::BaseAddress => self.last_page_mut().addr = val_u64(&mut l)?,
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_page_mut().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                            desc_lvl = 0;
                        }
                        Context::Registers => {
                            context_stack.push((Context::Registers, ilvl + 1));
                        }
                        Context::Instances => {
                            let mut inst_auto = is_auto(l)?;
                            if cfg.auto_legacy && inst_auto==InstMode::Automatic {
                                inst_auto = InstMode::AutoLegacy;
                            }
                            self.last_page_mut().inst_auto = inst_auto;
                            self.last_page_mut().instances_decl.decl_line = Some(line_num);
                            context_stack.push((Context::Instances, ilvl + 1));
                        }
                        Context::Optional => self.last_page_mut().optional = l.to_owned(),
                        Context::External => {
                            self.last_page_mut().external = true;
                            if !l.is_empty() {
                                self.last_page_mut().addr_width = val_u8.parse(l)?;
                            }
                        }
                        Context::AddrWidth => {
                            self.last_page_mut().addr_width = val_u8.parse(l)?
                        }
                        Context::HwClkEn => {
                            self.last_page_mut().clk_en = clk_en(l)?;
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                // Registers
                Context::Registers => {
                    let info = reg_incl_or_decl(&mut l)?;
                    match info {
                        Context::Include => {
                            self.last_page_mut()
                                .registers
                                .push(RegDefOrIncl::Include(l.to_owned()));
                            refs.insert(identifier(&mut l)?.to_owned());
                        }
                        Context::Registers => {
                            let mut r = reg_decl(l)?;
                            if !self.check_reg_uniq(&r.name) {
                                return Err(RifError::duplicated(info, &r.name));
                            }
                            if let Some(rif_name) = &r.group.pkg {
                                refs.insert(rif_name.to_owned());
                            }
                            // Record the source line so the declaration can be edited in place
                            r.src.decl_line = Some(line_num);
                            self.last_page_mut().registers.push(RegDefOrIncl::Def(Box::new(r)));
                            context_stack.push((Context::RegDecl, ilvl + 1));
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                Context::RegDecl => {
                    let info = reg_properties_or_item(&mut l)?;
                    match info {
                        Context::Info => context_stack.push((Context::Info, ilvl + 1)),
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            let hidden = self.last_hidden;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                self.last_reg_mut().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                            desc_lvl = 0;
                        }
                        Context::DescIntrEnable
                        | Context::DescIntrMask
                        | Context::DescIntrPending => {
                            self.last_hidden = is_hidden(&mut l)?;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_reg_mut().desc_intr_updt(&info, "", desc(l)?, hidden)?;
                            }
                            context_stack.push((info, ilvl + 1));
                        }
                        Context::PathStart(name) => {
                            let info_desc = intr_desc(&mut l)?;
                            self.last_hidden = is_hidden(&mut l)?;
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_reg_mut().desc_intr_updt(&info_desc, &name, desc(l)?, hidden)?;
                            }
                            context_stack.push((info_desc, ilvl + 1));
                        }
                        Context::HwClock => {
                            self.last_reg_mut().clk = Some(identifier_last(l)?.to_owned());
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Clock, line_num);
                        }
                        Context::HwClkEn => self.last_reg_mut().clk_en = clk_en(l)?,
                        Context::HwClear => {
                            let expr = opt_signal_or_expr(l)?;
                            let clear = if expr.is_none() {
                                Some(LogicExpr::Id(format!("{}_clr",self.last_reg().name).into()))
                            } else {
                                expr
                            };
                            self.last_reg_mut().clear = clear;
                        }
                        Context::HwLock => {
                            let expr = opt_signal_or_expr(l)?;
                            let lock = if let Some(e) = expr {
                                e
                            } else {
                                LogicExpr::Id(format!("{}_lock",self.last_reg().name).into())
                            };
                            self.last_reg_mut().lock = Lock::new(lock);
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Lock, line_num);
                        }
                        Context::HwReset => {
                            self.last_reg_mut().rst = Some(identifier_last(l)?.to_owned());
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Reset, line_num);
                        }
                        Context::External => {
                            self.last_reg_mut().external = ExternalKind::ReadWrite;
                            self.last_reg_mut().src.prop_lines.insert(RegProp::External, line_num);
                        }
                        Context::ExternalDone => {
                            self.last_reg_mut().external = ExternalKind::Done;
                            self.last_reg_mut().src.prop_lines.insert(RegProp::External, line_num);
                        }
                        Context::RegPulseWr => {
                            let clk = self.last_rif().sw_clocking.last().map(|sw| sw.clk.as_str()).unwrap_or("clk");
                            let n = reg_pulse_info(&mut l, clk, true)?;
                            self.last_reg_mut().pulse.push(RegPulseKind::Write(n));
                            self.last_reg_mut().src.prop_lines.insert(RegProp::WrPulse, line_num);
                        },
                        Context::RegPulseRd => {
                            let clk = self.last_rif().sw_clocking.last().map(|sw| sw.clk.as_str()).unwrap_or("clk");
                            let n = reg_pulse_info(&mut l, clk, false)?;
                            self.last_reg_mut().pulse.push(RegPulseKind::Read(n));
                            self.last_reg_mut().src.prop_lines.insert(RegProp::RdPulse, line_num);
                        },
                        Context::RegPulseAcc => {
                            let clk = self.last_rif().sw_clocking.last().map(|sw| sw.clk.as_str()).unwrap_or("clk");
                            let n = reg_pulse_info(&mut l, clk, false)?;
                            self.last_reg_mut().pulse.push(RegPulseKind::Access(n));
                            self.last_reg_mut().src.prop_lines.insert(RegProp::AccPulse, line_num);
                        },
                        Context::Interrupt => {
                            let info = reg_interrupt(&mut l)?;
                            if !l.trim().is_empty() {
                                // return Err(RifError::unsupported(Context::Interrupt, &format!("Invalid characters: '{l}'")));
                                eprintln!("[WARNING] Ignoring extra character '{l}' in interrupt definition of {}.{} (line {line_num})", self.last_rif().name, self.last_reg().name);
                            }
                            if info.5 == Some(true) && info.1 == Some(InterruptClr::Hw) {
                                return Err(RifError::unsupported(Context::Interrupt, "toggle is not compatible with hwclr"));
                            }
                            if info.6.as_ref().is_some_and(|s| s.starts_with('_')) {
                                return Err(RifError::unsupported(Context::Interrupt, "status suffix should not start with an underscore (it is added automatically)"));
                            }
                            self.last_reg_mut().interrupt.push(InterruptInfo::new("", info));
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Interrupt, line_num);
                        },
                        Context::InterruptAlt => {
                            let name = identifier(&mut l)?;
                            let mut info = reg_interrupt(&mut l)?;
                            // The status register is shared with the main interrupt: the clear scheme is always inherited
                            if info.5.is_some() {
                                eprintln!("[WARNING] Ignoring toggle in alternative interrupt {name} of {}.{} (line {line_num}): inherited from the main interrupt", self.last_rif().name, self.last_reg().name);
                            }
                            // Inherit from first defined interrupt
                            if let Some(intf_def) = self.last_reg().interrupt.first() {
                                if info.0.is_none() {info.0 = Some(intf_def.trigger);}
                                if info.1.is_none() {info.1 = Some(intf_def.clear);}
                                if info.2.is_none() {info.2 = intf_def.enable.clone();}
                                if info.3.is_none() {info.3 = intf_def.mask.clone();}
                                if info.4.is_none() {info.4 = Some(intf_def.pending);}
                                info.5 = Some(intf_def.toggle);
                                if info.6.is_none() {info.6 = intf_def.status.clone();}
                            }
                            if info.6.as_ref().is_some_and(|s| s.starts_with('_')) {
                                return Err(RifError::unsupported(Context::InterruptAlt, "status suffix should not start with an underscore (it is added automatically)"));
                            }
                            self.last_reg_mut().interrupt.push(InterruptInfo::new(name, info));
                            self.last_reg_mut().src.prop_lines.insert(RegProp::InterruptAlt, line_num);
                        },
                        Context::Optional => self.last_reg_mut().optional = l.to_owned(),
                        Context::OptionalAcc => self.last_reg_mut().optional_acc = field_acc(&mut l)?,
                        Context::Hidden => {
                            self.last_reg_mut().hidden();
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Visibility, line_num);
                        }
                        Context::Reserved => {
                            self.last_reg_mut().reserved();
                            self.last_reg_mut().src.prop_lines.insert(RegProp::Visibility, line_num);
                        }
                        Context::Item(_) => {
                            let mut f = field_decl(&mut l)?;
                            // Record the source line so the declaration can be edited in place
                            f.src.decl_line = Some(line_num);
                            if f.array != Width::Value(0) && matches!(f.pos, FieldPos::Size(Width::Param(_))) {
                                return Err(RifError::unsupported(info, &format!("Field {} is an array with generic width: not supported yet !", f.name)));
                            }
                            // A list of reset values only makes sense for a field array, or for a scalar field in an array of register instances (`reg{N}`).
                            // Otherwise only the first value would be used
                            if f.array == Width::Value(0) && f.reset.len() > 1 && self.last_reg().array_kind != RegArrayKind::Inst {
                                return Err(RifError::unsupported(info, &format!(
                                    "Field {} is not an array but has a list of {} reset values: use a single value or declare the field as an array", f.name, f.reset.len()
                                )));
                            }
                            if !self.last_reg().interrupt.is_empty() {
                                f.hw_acc = Access::WO;
                            }
                            if cfg.rsvd_kw.iter().any(|&kw| f.name==kw) {
                                if cfg.rsvd_err {
                                    return Err(RifError::keyword(&f.name));
                                } else {
                                    f.name = format!("_{}", f.name);
                                    println!("[WARNING] Field name {} is a reserved keyword !", f.name);
                                }
                            }
                            // A field name must be unique within a register
                            // (fields split over registers of the same group are handled at compilation with the partial property)
                            if self.last_reg().fields.iter().any(|fi| fi.name == f.name) {
                                return Err(RifError::duplicated(
                                    Context::Field,
                                    &format!("{} in register {}", f.name, self.last_reg().name)
                                ));
                            }
                            self.last_reg_mut().add_field(f);
                            context_stack.push((Context::Field, ilvl + 1));
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                // Fields properties
                Context::Field => {
                    let info = field_properties(&mut l)?;
                    match info {
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            let hidden = self.last_hidden;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                self.last_field_mut().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                            desc_lvl = 0;
                        }
                        Context::DescIntrEnable
                        | Context::DescIntrMask
                        | Context::DescIntrPending => {
                            self.last_hidden = is_hidden(&mut l)?;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_field_mut().desc_intr_updt(&info, desc(l)?, hidden);
                            }
                            context_stack.push((info, ilvl + 1));
                        }
                        Context::HwClock => self.last_field_mut().clk = Some(identifier_last(l)?.to_owned()),
                        Context::HwClkEn => self.last_field_mut().clk_en = clk_en(l)?,
                        Context::HwClear => {
                            let expr = opt_signal_or_expr(l)?;
                            let clear = if expr.is_none() {
                                Some(LogicExpr::Id(format!("{}_clr",self.last_field().name).into()))
                            } else {
                                expr
                            };
                            self.last_field_mut().clear = clear;
                        }
                        Context::HwAccess => {
                            self.last_field_mut().set_hw_acc(field_acc(&mut l)?);
                            self.last_field_mut().src.prop_lines.insert(FieldProp::HwAcc, line_num);
                        }
                        Context::HwSet => {
                            self.last_field_mut()
                                .set_hw_kind(FieldHwKind::Set(opt_signal_or_expr(l)?.map(|v| v.to_owned())))?;
                        }
                        Context::HwClr => {
                            self.last_field_mut()
                                .set_hw_kind(FieldHwKind::Clear(opt_signal_or_expr(l)?.map(|v| v.to_owned())))?;
                        }
                        Context::HwTgl => {
                            self.last_field_mut()
                                .set_hw_kind(FieldHwKind::Toggle(opt_signal_or_expr(l)?.map(|v| v.to_owned())))?;
                        }
                        Context::HwLock => {
                            let expr = opt_signal_or_expr(l)?;
                            let lock = if let Some(e) = expr {
                                e
                            } else {
                                LogicExpr::Id(format!("{}_lock",self.last_field().name).into())
                            };
                            self.last_field_mut().lock = Lock::new(lock);
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Lock, line_num);
                        }
                        Context::Pulse => {
                            let wo = self.last_field_mut().sw_kind==FieldSwKind::WriteOnly;
                            self.last_field_mut()
                                .set_sw_kind(FieldSwKind::W1Pulse(pulse_kind(l)?, wo))?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Pulse, line_num);
                        }
                        Context::Toggle => {
                            self.last_field_mut().set_sw_kind(FieldSwKind::W1Tgl)?;
                        }
                        Context::Password => {
                            self.last_field_mut().set_sw_kind(FieldSwKind::Password(password_info(l)?))?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Password, line_num);
                        }
                        Context::Interrupt => {
                            let reg_default = self.last_reg().interrupt.first()
                                .map(|intr| InterruptInfoField { trigger: Some(intr.trigger), clear: Some(intr.clear), toggle: Some(intr.toggle) })
                                .unwrap_or_default();
                            let ovr = field_interrupt(&mut l)?;
                            let toggle = ovr.toggle.or(reg_default.toggle).unwrap_or(false);
                            if toggle && ovr.clear.or(reg_default.clear) == Some(InterruptClr::Hw) {
                                return Err(RifError::unsupported(Context::Interrupt, "toggle is not compatible with hwclr (use notoggle to disable it on this field)"));
                            }
                            self.last_field_mut().set_intr_ovr(ovr, reg_default);
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Interrupt, line_num);
                        }
                        Context::SwSet => {
                            return Err(RifError::unsupported(info, l));
                        }
                        Context::Signed => {
                            self.last_field_mut().set_signed();
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Signed, line_num);
                        }
                        Context::HwWe => {
                            self.last_field_mut().set_hw_kind(FieldHwKind::WriteEn(
                                opt_signal_or_expr(l)?.map(|v| v.to_owned()),
                            ))?;
                        }
                        Context::HwWel => {
                            self.last_field_mut().set_hw_kind(FieldHwKind::WriteEnL(
                                opt_signal_or_expr(l)?.map(|v| v.to_owned()),
                            ))?;
                        }
                        Context::Counter => {
                            self.last_field_mut()
                                .set_hw_kind(FieldHwKind::Counter(counter_def(l)?))?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Counter, line_num);
                        }
                        Context::Partial => self.last_field_mut().partial.0 = Some(val_u16(&mut l)?),
                        Context::Hidden => {
                            self.last_field_mut().hidden();
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Visibility, line_num);
                        }
                        Context::Reserved => {
                            self.last_field_mut().reserved();
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Visibility, line_num);
                        }
                        Context::Disabled => {
                            self.last_field_mut().disabled(parse_expr(l)?);
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Visibility, line_num);
                        }
                        Context::Optional => self.last_field_mut().optional = parse_expr(l)?,
                        Context::ArrayPosIncr => {
                            self.last_field_mut().array_pos_incr = val_u8(&mut l)?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::ArrayPosIncr, line_num);
                        }
                        Context::ArrayPartial => self.last_field_mut().partial.1 = val_u16(&mut l)?,
                        Context::Enum => {
                            let regname = self.last_reg().get_group_name().to_owned();
                            let enum_kind = EnumKind::new( enum_kind(&mut l)?, &regname, &self.last_field_mut().name);
                            let mut desc = (desc(l)?).to_owned();
                            if let Some(enum_name) = enum_kind.name() {
                                if !self.last_rif().enum_defs.iter().any(|d| d.name==enum_name) {
                                    // set the enum description to the one from the field if none was provided
                                    if desc.is_empty() {
                                        desc = self.last_field_mut().description.get_short(true);
                                    }
                                    let mut enum_def = EnumDef::new(enum_name.to_owned(), desc);
                                    enum_def.src.decl_line = Some(line_num);
                                    last_enum = Some(enum_def.name.to_owned());
                                    self.last_rif_mut().enum_defs.push(enum_def);
                                    context_stack.push((Context::Enum, ilvl + 1));
                                } else {
                                    last_enum = None;
                                }
                            }
                            self.last_field_mut().enum_kind = enum_kind;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::EnumKind, line_num);
                        }
                        Context::Limit => {
                            self.last_field_mut().limit = limit_def(l)?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::Limit, line_num);
                        }
                        Context::FieldFrac => {
                            self.last_field_mut().nb_frac = val_isize(&mut l)?;
                            self.last_field_mut().src.prop_lines.insert(FieldProp::NbFrac, line_num);
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                // Description
                Context::Description => {
                    let mut txt = String::with_capacity(l.len());
                    if desc_lvl==0 {
                        desc_lvl = ilvl;
                    } else if ilvl > desc_lvl {
                        txt.push_str(&" ".repeat(ilvl - desc_lvl));
                    }
                    txt.push_str(desc(l)?);
                    let hidden = self.last_hidden;
                    match context_stack.get(context_stack.len() - 2) {
                        Some((Context::Rifmux, _))  => self.last_rifmux().description.updt(&txt, hidden),
                        Some((Context::Rif, _))     => self.last_rif_mut().description.updt(&txt, hidden),
                        Some((Context::Page, _))    => self.last_page_mut().description.updt(&txt, hidden),
                        Some((Context::RegDecl, _)) => self.last_reg_mut().description.updt(&txt, hidden),
                        Some((Context::Field, _))   => self.last_field_mut().description.updt(&txt, hidden),
                        Some((Context::RifInst, _)) => self.last_rif_inst().description.updt(&txt, hidden),
                        Some((Context::RegInst, _)) => self.last_reg_inst().desc_updt(&ovr_idx, &txt, hidden),
                        _ => unreachable!(), // Should never fail
                    }
                }
                Context::DescIntrEnable |
                Context::DescIntrMask |
                Context::DescIntrPending => {
                    let hidden = self.last_hidden;
                    match context_stack.get(context_stack.len() - 2) {
                        Some((Context::RegDecl, _)) => self.last_reg_mut().desc_intr_updt(&cntxt.0, "", desc(l)?, hidden)?,
                        Some((Context::Field, _))   => self.last_field_mut().desc_intr_updt(&cntxt.0, desc(l)?, hidden),
                        _ => unreachable!(), // Should never fail
                    }

                }
                Context::Info => {
                    match context_stack.get(context_stack.len() - 2) {
                        Some((Context::Rifmux, _)) => self.last_rifmux().add_info(key_val(l)?),
                        Some((Context::Rif, _)   ) => self.last_rif_mut().add_info(key_val(l)?),
                        // Some((Context::Page,_))    => parser.last_page().add_info(key_val(l)?),
                        Some((Context::RegDecl, _)) => self.last_reg_mut().add_info(key_val(l)?),
                        Some((Context::RegInst, _)) => self.last_reg_inst().add_info(&ovr_idx, key_val(l)?),
                        c => unreachable!("{:?}", c), // Should never fail
                    }
                }
                // Enum definition
                Context::Enum => {
                    if let Some(name) = &last_enum {
                        let mut entry = enum_entry(l)?;
                        entry.src.decl_line = Some(line_num);
                        if let Ok(field_width) = self.last_field().width((&empty_params, &empty_generics)) && entry.value as u16 >= (1<<field_width) {
                            return Err(RifError::generic(&format!("Enum value {name}.{} = {}, does not fit the field width {field_width}", entry.name, entry.value)));
                        }
                        self.last_rif_mut().add_enum_entry(name, entry)?;
                    }
                }
                // Instances
                Context::Instances => {
                    let mut inst = reg_inst(l)?;
                    if let AddressOffset::Value(addr) = &inst.addr.offset && (addr & self.last_data_width.addr_mask()) != 0 {
                        return Err(RifErrorKind::AddrUnaligned.into())
                    }
                    // Record the source line so the declaration can be edited in place
                    inst.src.decl_line = Some(line_num);
                    self.last_page_mut().instances.push(inst);
                    context_stack.push((Context::RegInst, ilvl + 1));
                }
                // Parse properties of RIF
                Context::Rifmux => {
                    let info = rifmux_properties(&mut l)?;
                    match info {
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_rifmux().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                        }
                        Context::Info => context_stack.push((Context::Info, ilvl + 1)),
                        Context::Interface => {
                            let intf = val_intf(&mut l)?;
                            // Default clock/reset for APB
                            let no_sw_clk = self.last_rifmux().sw_clocking.is_empty();
                            if no_sw_clk {
                                let sw_clocking = if intf == Interface::Apb {
                                    ClockingInfo::new_apb()
                                } else {ClockingInfo::default()};
                                self.last_rifmux().sw_clocking.push(sw_clocking);
                            }
                            self.last_rifmux().interface = intf;
                        }
                        Context::AddrWidth => self.last_rifmux().addr_width = val_u8(&mut l)?,
                        Context::DataWidth => {
                            let w = val_u8(&mut l)?.try_into()?;
                            self.last_rifmux().data_width = w;
                            self.last_data_width = w;
                        }
                        Context::Parameters => context_stack.push((Context::Parameters, ilvl + 1)),
                        Context::Generics => context_stack.push((Context::Generics, ilvl + 1)),
                        Context::SwClock => self.last_rifmux().set_sw_clk(vec_id(l)?),
                        Context::SwClkEn => self.last_rifmux().set_sw_clken(vec_id(l)?),
                        Context::SwReset => {
                            let idx = self.rst_idx.0;
                            self.last_rifmux().set_sw_rst(idx, reset_def(l)?);
                            self.rst_idx.0 += 1;
                        }
                        Context::Enable => self.last_rifmux().enable = bool_or_default(l, true)?,
                        Context::RifmuxMap => context_stack.push((Context::RifmuxMap, ilvl + 1)),
                        Context::RifmuxTop => {
                            self.last_rifmux().top = Some(RifmuxTop::new(identifier_last(l)?));
                            context_stack.push((Context::RifmuxTop, ilvl + 1))
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                Context::RifmuxMap |
                Context::RifmuxGroup => {
                    // Group properties (applied to all instances of the group) are tried first, on a copy since a failing parser may consume input
                    if cntxt.0 == Context::RifmuxGroup {
                        let mut probe = l;
                        if let Ok(Context::Enable) = rifmux_group_properties(&mut probe) {
                            let en = bool_or_default(probe, true)?;
                            if let Some(g) = self.last_rifmux().groups.last_mut() {
                                g.enable = Some(en);
                            }
                            continue;
                        }
                    }
                    let info = rifmux_map(&mut l)?;
                    match info {
                        Context::Item(_) => {
                            let r = rif_inst(l, &self.last_group)?;
                            if let RifType::Rif(n) = &r.rif_type {
                                refs.insert(n.to_owned());
                            }
                            self.last_rifmux().items.push(r);
                            context_stack.push((Context::RifInst, ilvl + 1));
                        }
                        Context::RifmuxGroup => {
                            let group = rifmux_group(l)?;
                            self.last_group = group.name.clone();
                            group_line = line_num;
                            self.last_rifmux().groups.push(group);
                            context_stack.push((Context::RifmuxGroup, ilvl + 1));
                        },
                        _ => return Err(RifError::unsupported(info, l)),
                    }
                }
                Context::RifmuxTop => {
                    let (key,val) = key_val(l)?;
                    self.last_rifmux().add_top_prefix(key, val);
                }
                Context::RegInst => {
                    ovr_idx.clear();
                    let info = reg_inst_properties(&mut l)?;
                    match info {
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            let hidden = self.last_hidden;
                            block_start_line = Some(line_num);
                            if !l.is_empty() {
                                self.last_reg_inst().desc_updt(&ovr_idx, desc(l)?, hidden);
                            }
                            if !hidden {
                                self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::Description, line_num);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                            desc_lvl = 0;
                        }
                        Context::Optional => {
                            self.last_reg_inst().set_optional(&ovr_idx, parse_expr(l)?);
                            self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::Optional, line_num);
                        }
                        Context::OptionalAcc => {
                            self.last_reg_inst().set_optional_acc(&ovr_idx, field_acc(&mut l)?);
                            self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::OptionalAcc, line_num);
                        }
                        Context::HwAccess => {
                            self.last_reg_inst().set_hw_acc(&ovr_idx, field_acc(&mut l)?);
                            self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::Hw, line_num);
                        }
                        Context::Hidden => {
                            let v = if bool_or_default(l, true)? {
                                Visibility::Hidden
                            } else {
                                Visibility::Full
                            };
                            self.last_reg_inst().set_visibility(&ovr_idx, v);
                        }
                        Context::RegIndex(i) => {
                            ovr_idx.set_reg_list(i);
                            let info = reg_inst_array_properties(&mut l)?;
                            match info {
                                Context::Description => {
                                    self.last_hidden = is_hidden(&mut l)?;
                                    let hidden = self.last_hidden;
                                    block_start_line = Some(line_num);
                                    if !l.is_empty() {
                                        self.last_reg_inst().desc_updt(&ovr_idx, desc(l)?, hidden);
                                    }
                                    if !hidden {
                                        self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::Description, line_num);
                                    }
                                    context_stack.push((Context::Description, ilvl + 1));
                                    desc_lvl = 0;
                                }
                                Context::Optional => {
                                    self.last_reg_inst().set_optional(&ovr_idx,  parse_expr(l)?);
                                    self.last_reg_inst().stamp_prop(&ovr_idx, RegOverrideProp::Optional, line_num);
                                }
                                Context::Address(addr) => {
                                    self.last_reg_inst().set_addr(&ovr_idx, addr);
                                }
                                Context::Hidden => {
                                    let v = if bool_or_default(l, true)? {
                                        Visibility::Hidden
                                    } else {
                                        Visibility::Full
                                    };
                                    self.last_reg_inst().set_visibility(&ovr_idx, v);
                                }
                                Context::Reserved => {
                                    let v = if bool_or_default(l, true)? {
                                        Visibility::Reserved
                                    } else {
                                        Visibility::Full
                                    };
                                    self.last_reg_inst().set_visibility(&ovr_idx, v);
                                }
                                Context::Disabled => {
                                    self.last_reg_inst()
                                        .set_visibility(&ovr_idx, Visibility::Disabled);
                                }
                                Context::HwAccess => {
                                    return Err(RifError::unsupported(info, l));
                                }
                                Context::Item(n) => {
                                    ovr_idx.set_field_name(n);
                                    self.parse_inst_field(&mut context_stack, ilvl, &ovr_idx, &mut l, line_num, &mut block_start_line)?;
                                }
                                _ => {
                                    return Err(RifError::unsupported(info, l));
                                }
                            }
                        }
                        Context::Item(n) => {
                            ovr_idx.set_field_name(n);
                            self.parse_inst_field(&mut context_stack, ilvl, &ovr_idx, &mut l, line_num, &mut block_start_line)?;
                        }
                        Context::FieldIndex((n,i)) => {
                            ovr_idx.set_field_list(n,i);
                            self.parse_inst_field(&mut context_stack, ilvl, &ovr_idx, &mut l, line_num, &mut block_start_line)?;
                        }
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                Context::RifInst => {
                    let info = rif_inst_properties(&mut l)?;
                    match info {
                        Context::Description => {
                            self.last_hidden = is_hidden(&mut l)?;
                            if !l.is_empty() {
                                let hidden = self.last_hidden;
                                self.last_rif_inst().description.updt(desc(l)?, hidden);
                            }
                            context_stack.push((Context::Description, ilvl + 1));
                        }
                        Context::Suffix => {
                            self.last_rif_inst().add_suffix(rif_inst_suffix(l)?);
                        }
                        Context::Parameters => context_stack.push((Context::Parameters, ilvl + 1)),
                        Context::Optional => {
                            let o = if let Ok(en) = rif_inst_optional_en(l) {en}
                                else {ItemOptional::Expr(parse_expr(l)?)};
                            self.last_rif_inst().optional = o;
                        }
                        Context::Enable => self.last_rif_inst().enable = Some(bool_or_default(l, true)?),
                        _ => {
                            return Err(RifError::unsupported(info, l));
                        }
                    }
                }
                // Unimplemented context
                _ => {
                    return Err(RifError::unsupported(cntxt.0.clone(), l));
                }
            }
            // Potentially finish parsing end of line based on new context
        }
        // Ensure a default clocks are defined
        for rif in self.rifs.values_mut() {
            if rif.hw_clocking.is_empty() {
                rif.hw_clocking.push(ClockingInfo::default());
            }
            if rif.sw_clocking.is_empty() {
                rif.sw_clocking.push(ClockingInfo::default());
            }
        }
        Ok(refs)
    }

    /// Quick access to currently active object
    /// Suppose the function cannot fail since
    /// it should only be called in context where a new element was added
    fn last_rifmux(&mut self) -> &mut Rifmux {
        self.rifmux.get_mut(&self.last_obj).expect("No RIFMux")
    }

    /// Return mutable reference to last RIF instance in a rifmux
    fn last_rif_inst(&mut self) -> &mut RifmuxItem {
        self.rifmux
            .get_mut(&self.last_obj)
            .expect("No RIFMux")
            .items
            .last_mut()
            .expect("No RIF Instance")
    }

    /// Return reference to last RIF definition
    fn last_rif(&self) -> &Rif {
        self.rifs.get(&self.last_obj).expect("No RIF")
    }

    /// Return mutable reference to last RIF definition
    fn last_rif_mut(&mut self) -> &mut Rif {
        self.rifs.get_mut(&self.last_obj).expect("No RIF")
    }

    fn last_page_mut(&mut self) -> &mut RifPage {
        self.last_rif_mut().pages.last_mut().expect("No Page")
    }

    fn last_page(&self) -> &RifPage {
        self.rifs.get(&self.last_obj).expect("No RIF").pages.last().expect("No Page")
    }

    fn last_reg_mut(&mut self) -> &mut RegDef {
        self.last_page_mut()
            .registers
            .last_mut()
            .expect("No Registers definition")
            .get_regdef_mut()
            .expect("Not a register definition !")
    }

    fn last_reg(&self) -> &RegDef {
        self.last_page()
            .registers
            .last()
            .expect("No Registers definition")
            .get_regdef()
            .expect("Not a register definition !")
    }

    fn last_reg_inst(&mut self) -> &mut RegInst {
        self.last_page_mut()
            .instances
            .last_mut()
            .expect("No Registers instance")
    }

    fn last_field(&self) -> &Field {
        self.last_reg().fields.last().expect("No Fields")
    }

    fn last_field_mut(&mut self) -> &mut Field {
        self.last_reg_mut().fields.last_mut().expect("No Fields")
    }

    fn parse_inst_field(
        &mut self,
        context_stack: &mut ContextStack,
        ilvl: usize,
        ovr_idx: &OverrideIndex,
        line: &mut &str,
        line_num: usize,
        block_start_line: &mut Option<usize>,
    ) -> Result<(), RifError> {
        let info = reg_inst_field_properties(line)?;
        // Stamps every `FieldOverride` entry `ovr_idx` targets: whole-field, a single field index, or a field index list
        let stamp = |this: &mut Self, prop: FieldOverrideProp| {
            this.last_reg_inst().stamp_field_prop(ovr_idx, prop, line_num);
        };
        match info {
            Context::Description => {
                self.last_hidden = is_hidden(line)?;
                let hidden = self.last_hidden;
                *block_start_line = Some(line_num);
                if !line.is_empty() {
                    self.last_reg_inst().desc_updt(ovr_idx, desc(line)?, hidden);
                }
                if !hidden {
                    stamp(self, FieldOverrideProp::Description);
                }
                context_stack.push((Context::Description, ilvl + 1));
            }
            Context::Optional => self.last_reg_inst().set_optional(ovr_idx,  parse_expr(line)?),
            Context::Hidden => {
                let v = if bool_or_default(line, true)? {
                    Visibility::Hidden
                } else {
                    Visibility::Full
                };
                self.last_reg_inst().set_visibility(ovr_idx, v);
            }
            Context::Reserved => {
                let v = if bool_or_default(line, true)? {
                    Visibility::Reserved
                } else {
                    Visibility::Full
                };
                self.last_reg_inst().set_visibility(ovr_idx, v);
            }
            Context::Disabled => {
                self.last_reg_inst().set_visibility(ovr_idx, Visibility::Disabled);
                if let Ok(r) = reset_val_list(line) {
                    self.last_reg_inst().set_reset(ovr_idx, r).map_err(|e| RifError::generic(&e))?;
                }
                stamp(self, FieldOverrideProp::Reset);
            }
            Context::HwReset => {
                self.last_reg_inst().set_reset(ovr_idx, reset_val_list(line)?).map_err(|e| RifError::generic(&e))?;
                stamp(self, FieldOverrideProp::Reset);
            }
            Context::Limit => {
                self.last_reg_inst().set_limit(ovr_idx, limit_def(line)?);
            }
            Context::Info => context_stack.push((Context::Info, ilvl + 1)),
            _ => {
                return Err(RifError::unsupported(info, line));
            }
        }
        Ok(())
    }

    pub fn get_rif<'a>(&'a self, name: &'a str) -> Option<&'a Rif>{
        get_rif(&self.rifs, name)
    }

    pub fn get_rifmux<'a>(&'a self, name: &'a str) -> Option<&'a Rifmux>{
        get_rif(&self.rifmux, name)
    }

    /// Check that a register is uniquely defined
    pub fn check_reg_uniq(&self, name: &str) -> bool {
        let rif = self.rifs.get(&self.last_obj).expect("No RIF");
        for page in &rif.pages {
            if page.registers.iter()
                    .filter_map(|r| if let RegDefOrIncl::Def(d) = r {Some(d)} else {None})
                    .any(|r| r.name == name) {
                return false;
            }
        }
        true
    }
}


/// Scan a directory for `.rif` files, mapping each file's normalized name to its path.
pub fn scan_rif_dir<P: AsRef<Path>>(dir: P) -> HashMap<String, PathBuf> {
    let mut flist = HashMap::new();
    let Ok(files) = fs::read_dir(dir.as_ref()) else {
        eprintln!("Unable to read include dir '{:?}'", dir.as_ref());
        return flist;
    };
    flist.extend(
        files.filter_map(Result::ok)
            .map(|p| p.path())
            .filter(|p| p.extension().map(|s| s == "rif").unwrap_or(false))
            .filter_map(|p| {
                let rifname = remove_rif(p.file_stem()?.to_str()?).to_owned();
                Some((rifname, p))
            })
    );
    flist
}

/// Find the `.rif` file that declares `name`, searching `dirs` in order (a later directory's
/// match overrides an earlier one, mirroring [`RifGenSrc::from_file`]'s own precedence between
/// a file's own directory and its include paths).
pub fn find_rif_file<P: AsRef<Path>>(name: &str, dirs: &[P]) -> Option<PathBuf> {
    let key = remove_rif(name);
    dirs.iter().filter_map(|dir| scan_rif_dir(dir).remove(key)).last()
}

// Remove prefix/suffix rif from a string
pub fn remove_rif(name: &str) -> &str {
    match name {
        s if s.starts_with("rif_") => &s[4..],
        s if s.ends_with("_rif") => &s[..s.len()-4],
        s if s.starts_with("rifmux_") => &s[7..],
        s if s.ends_with("_rifmux") => &s[..s.len()-7],
        s  => s,
    }
}

/// Try to find a rif name in a Hashmap, by checking the name, name_rif and rif_name
pub fn get_rif<'a,T>(dict: &'a HashMap<String,T>, key: &'a str) -> Option<&'a T> {
    if dict.contains_key(key) {
        return dict.get(key);
    }
    for i in 0..4 {
        let k  = match i {
            0 => key.to_owned() + "_rif",
            1 => key.to_owned() + "_rif_mux",
            2 => "rif_".to_owned() + key,
            _ => "rif_mux_".to_owned() + key,
        };
        if dict.contains_key(&k) {
            return dict.get(&k);
        }
    }
    // Everything failed ? return None
    // println!("[get_rif] Unable to find {} in {:?}", key, dict.keys().collect::<Vec<&String>>());
    None
}

/// Try to find a rif name in a Hashmap, by checking the name, name_rif and rif_name
pub fn get_rif_mut<'a,T>(dict: &'a mut HashMap<String,T>, key: &'a str) -> Option<&'a mut T> {
    if dict.contains_key(key) {
        return dict.get_mut(key);
    }
    for i in 0..4 {
        let k  = match i {
            0 => key.to_owned() + "_rif",
            1 => key.to_owned() + "_rif_mux",
            2 => "rif_".to_owned() + key,
            _ => "rif_mux_".to_owned() + key,
        };
        if dict.contains_key(&k) {
            return dict.get_mut(&k);
        }
    }
    // Everything failed ? return None
    // println!("[get_rif] Unable to find {} in {:?}", key, dict.keys().collect::<Vec<&String>>());
    None
}

#[cfg(test)]
pub(crate) mod tests_parsing {
    use super::*;

    /// Parse a RIF content written in a temporary file: `regs` is the content of the page (registers and instances)
    pub(crate) fn parse_rif(name: &str, regs: &str) -> Result<RifGenSrc, RifError> {
        parse_rif_with(name, "", regs)
    }

    /// Same as `parse_rif` with extra RIF properties (e.g. parameters), indented by 2 spaces, added before the page
    pub(crate) fn parse_rif_with(name: &str, props: &str, regs: &str) -> Result<RifGenSrc, RifError> {
        let dir = std::env::temp_dir().join(format!("yarig_test_{}_{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.rif"));
        let content = format!(
            "rif: {name}\n  addrWidth: 9\n  dataWidth: 32\n  interface: apb\n  swClock: clk_rif\n  swReset: rst_rif_n activeLow async\n{props}  - Main : \"Main Page\"\n    baseAddress : 0x0\n    registers:\n{regs}"
        );
        fs::write(&path, content).unwrap();
        let cfg = ParserCfg::new(RsvdKeywordSel { sv: false, vhdl: false, error: false }, false);
        let res = RifGenSrc::from_file(&path, &[], &cfg);
        let _ = fs::remove_dir_all(&dir);
        res
    }

    #[test]
    fn test_scalar_field_reset_list() {
        // A reset list on a scalar field is meaningless (only the first value would be used): reject it
        for regs in [
            "      - reg0 : \"Register\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n",
            "      - reg0[3] : \"Register array\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n",
        ] {
            let err = parse_rif("scalar_rst_list", regs)
                .expect_err("Reset list on a scalar field should be an error");
            assert_eq!(err.kind, RifErrorKind::Unsupported, "{err}");
            assert!(err.txt.contains("fa"), "{}", err.txt);
        }
        // Single value (even in braces), lists on field arrays and lists on a register instances array are fine
        for regs in [
            "      - reg0{3} : \"Register instances array\"\n        - fa = {1,2,3} 3:0 \"Field A\"\n",
            "      - reg0 : \"Register\"\n        - fa = 1 3:0 \"Field A\"\n",
            "      - reg0 : \"Register\"\n        - fa = {1} 3:0 \"Field A\"\n",
            "      - reg0[3] : \"Register array\"\n        - fa = 0x321 11:0 \"Field A\"\n",
            "      - reg0 : \"Register\"\n        - key[3] = {1,2,3} 3:0 \"Keys\"\n          arrayPosIncr 4\n",
            "      - reg0[2] : \"Register array\"\n        - key[2] = {1,2,3,4} 7:0 \"Keys\"\n",
        ] {
            parse_rif("scalar_rst_ok", regs).unwrap_or_else(|e| panic!("{regs}\n=> {e}"));
        }
    }

    #[test]
    fn test_rif_outputs() {
        let regs = "      - reg0 : \"Register\"
        - fa = 0 3:0 \"Field A\"
          limit [0:5]
";
        // Default: no output
        let src = parse_rif_with("outputs_none", "", regs).unwrap();
        assert!(!src.rifs.values().next().unwrap().outputs.reject);
        // Property with different casing
        for v in ["reject", "Reject", "REJECT", "  reject  "] {
            let src = parse_rif_with("outputs_reject", &format!("  outputs: {v}
"), regs).unwrap();
            let rif = src.rifs.values().next().unwrap();
            assert!(rif.outputs.reject, "{v}");
            assert_eq!(rif.fmt_prop(RifProp::Outputs, ""), Some("outputs: reject".to_owned()));
        }
        // Unknown output
        let err = parse_rif_with("outputs_err", "  outputs: foo
", regs).expect_err("unknown output should be rejected");
        assert!(err.txt.contains("foo") && err.txt.contains("reject"), "{}", err.txt);
        // Nothing serialized when no output is enabled
        let src = parse_rif_with("outputs_none2", "", regs).unwrap();
        assert_eq!(src.rifs.values().next().unwrap().fmt_prop(RifProp::Outputs, ""), None);
    }

    #[test]
    fn test_rif_outputs_list() {
        assert_eq!(RifOutputs::parse(""), Ok(RifOutputs::default()));
        assert_eq!(RifOutputs::parse("reject"), Ok(RifOutputs {reject: true}));
        assert_eq!(RifOutputs::parse("Reject, reject"), Ok(RifOutputs {reject: true}));
        assert!(RifOutputs::parse("reject, unknown").is_err());
        assert!(RifOutputs::default().is_empty());
        assert_eq!(RifOutputs {reject: true}.to_rif(), "reject");
    }

    fn find_reg<'a>(src: &'a RifGenSrc, name: &str) -> &'a crate::rifgen::RegDef {
        src.rifs.values()
            .flat_map(|r| r.pages.iter())
            .flat_map(|p| p.registers.iter())
            .find_map(|r| match r {
                crate::rifgen::RegDefOrIncl::Def(d) if d.name == name => Some(d),
                _ => None,
            })
            .unwrap_or_else(|| panic!("register {name} not found"))
    }

    #[test]
    fn test_interrupt_toggle() {
        use crate::rifgen::{FieldProp, RegProp};
        let regs = concat!(
            "      - reg0 : \"Interrupt\"\n",
            "        interrupt rising en mask w1clr toggle\n",
            "        alt other en=1 mask=2\n",
            "        - fa = 0 0:0 \"Inherit\"\n",
            "        - fb = 0 1:1 \"Disabled\"\n",
            "          interrupt notoggle\n",
            "        - fc = 0 2:2 \"Explicit\"\n",
            "          interrupt falling toggle\n",
            "      - reg1 : \"Interrupt without toggle\"\n",
            "        interrupt high w1clr\n",
            "        - fa = 0 0:0 \"Default\"\n",
            "        - fb = 0 1:1 \"Enabled\"\n",
            "          interrupt toggle\n",
            "        - fc = 0 2:2 \"Hardware clear\"\n",
            "          interrupt hwclr\n",
        );
        let src = parse_rif("intr_toggle", regs).unwrap_or_else(|e| panic!("{e}"));
        let r0 = find_reg(&src, "reg0");
        assert!(r0.interrupt[0].toggle);
        // Alternative interrupt shares the status register: the clear scheme is inherited
        assert!(r0.interrupt[1].toggle);
        let toggles: Vec<_> = r0.fields.iter().map(|f| (f.intr_ovr.toggle, f.intr_toggle(r0.interrupt[0].toggle))).collect();
        assert_eq!(toggles, [(None, true), (Some(false), false), (Some(true), true)]);
        let r1 = find_reg(&src, "reg1");
        assert!(!r1.interrupt[0].toggle);
        let toggles: Vec<_> = r1.fields.iter().map(|f| (f.intr_ovr.toggle, f.intr_toggle(r1.interrupt[0].toggle))).collect();
        assert_eq!(toggles, [(None, false), (Some(true), true), (None, false)]);
        // Serialization keeps the property
        assert_eq!(r0.fmt_prop(RegProp::Interrupt, ""), Some("interrupt rising w1clr en=0 mask=0 toggle".to_owned()));
        assert_eq!(r1.fmt_prop(RegProp::Interrupt, ""), Some("interrupt high w1clr".to_owned()));
        assert_eq!(r0.fields[0].fmt_prop(FieldProp::Interrupt, ""), None);
        assert_eq!(r0.fields[1].fmt_prop(FieldProp::Interrupt, ""), Some("interrupt notoggle".to_owned()));
        assert_eq!(r0.fields[2].fmt_prop(FieldProp::Interrupt, ""), Some("interrupt falling toggle".to_owned()));
        assert_eq!(r1.fields[1].fmt_prop(FieldProp::Interrupt, ""), Some("interrupt toggle".to_owned()));
    }

    #[test]
    fn test_interrupt_toggle_hwclr() {
        // toggle is not compatible with a hardware clear, whether set on the register or inherited by a field
        for regs in [
            "      - reg0 : \"Interrupt\"\n        interrupt high hwclr toggle\n        - fa = 0 0:0 \"Field A\"\n",
            "      - reg0 : \"Interrupt\"\n        interrupt high w1clr toggle\n        - fa = 0 0:0 \"Field A\"\n          interrupt hwclr\n",
            "      - reg0 : \"Interrupt\"\n        interrupt high hwclr\n        - fa = 0 0:0 \"Field A\"\n          interrupt toggle\n",
        ] {
            let err = parse_rif("intr_toggle_hwclr", regs).expect_err(regs);
            assert_eq!(err.kind, RifErrorKind::Unsupported, "{err}");
            assert!(err.txt.contains("hwclr"), "{}", err.txt);
        }
        // Explicitly disabled on the field it is fine
        parse_rif("intr_toggle_hwclr_ok", "      - reg0 : \"Interrupt\"\n        interrupt high w1clr toggle\n        - fa = 0 0:0 \"Field A\"\n          interrupt hwclr notoggle\n")
            .unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn test_interrupt_status() {
        use crate::comp::comp_inst::Comp;
        use crate::rifgen::{InterruptSuffixes, SuffixTargets};
        let regs = |main: &str, alt: &str, inst: &str| format!(
            "      - irq : \"Interrupt\"
        interrupt rising w1clr en mask {main}
        alt other en mask pending {alt}
        - fa = 0 0:0 \"Field A\"
    instances:{inst}
"
        );
        // Names of the registers generated for the page
        let names = |regs: &str, global: &InterruptSuffixes| -> Result<Vec<String>, String> {
            let src = parse_rif("intr_status", regs).unwrap_or_else(|e| panic!("{e}"));
            let comp = Comp::compile_with_cfg(&src, &HashMap::new(), SuffixTargets::default(), global, &ParamValues::new())?;
            let Comp::Rif(rif) = comp else {panic!("RIF expected")};
            Ok(rif.pages.iter().flat_map(|p| p.regs.iter().map(|r| r.reg_name.clone())).collect())
        };
        let default = InterruptSuffixes::default();
        let global = InterruptSuffixes {status: "glob".to_owned(), ..Default::default()};
        // Parsing: the alternative interrupt inherits the status of the main one, unless it defines its own
        let src = parse_rif("intr_status_parse", &regs("status=st", "", " auto")).unwrap_or_else(|e| panic!("{e}"));
        let r = find_reg(&src, "irq");
        assert_eq!(r.interrupt[0].status.as_deref(), Some("st"));
        assert_eq!(r.interrupt[1].status.as_deref(), Some("st"));
        assert_eq!(r.fmt_prop(RegProp::Interrupt, ""), Some("interrupt rising w1clr en=0 mask=0 status=st".to_owned()));
        let src = parse_rif("intr_status_parse", &regs("status=st", "status=al", " auto")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(find_reg(&src, "irq").interrupt[1].status.as_deref(), Some("al"));
        let src = parse_rif("intr_status_parse", &regs("", "", " auto")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(find_reg(&src, "irq").interrupt[0].status, None);
        // Automatic instances use the status of the interrupt, with precedence over the global setting
        let auto = regs("status=st", "", " auto");
        let expected = ["irq_st", "irq_en", "irq_mask", "irq_other_st", "irq_other_en", "irq_other_mask", "irq_other_pending"];
        assert_eq!(names(&auto, &default).unwrap(), expected);
        assert_eq!(names(&auto, &global).unwrap(), expected);
        let auto = regs("", "status=al", " auto");
        assert_eq!(names(&auto, &global).unwrap(), ["irq_glob", "irq_en", "irq_mask", "irq_other_al", "irq_other_en", "irq_other_mask", "irq_other_pending"]);
        // Without property the global setting still applies
        assert_eq!(names(&regs("", "", " auto"), &global).unwrap()[0], "irq_glob");
        assert_eq!(names(&regs("", "", " auto"), &default).unwrap()[0], "irq");
        // Manual instances: the status register is found by its name with the suffix, whatever the global setting
        let manual = regs("status=st", "", "
      - irq_st
      - irq_en
      - irq_mask
      - irq_other_st
      - irq_other_en
      - irq_other_mask
      - irq_other_pending");
        assert_eq!(names(&manual, &default).unwrap(), expected);
        assert_eq!(names(&manual, &global).unwrap(), expected);
        // Manual instances without any suffix: the status register of the alternative interrupt is found by its name
        let manual = regs("", "", "
      - irq
      - irq_en
      - irq_mask
      - irq_other
      - irq_other_en
      - irq_other_mask
      - irq_other_pending");
        assert_eq!(names(&manual, &default).unwrap(), ["irq", "irq_en", "irq_mask", "irq_other", "irq_other_en", "irq_other_mask", "irq_other_pending"]);
        // Invalid: leading underscore, or name conflicting with another register of the interrupt
        let err = parse_rif("intr_status_bad", &regs("status=_st", "", " auto")).expect_err("leading underscore");
        assert_eq!(err.kind, RifErrorKind::Unsupported, "{err}");
        let err = names(&regs("status=en", "", " auto"), &default).expect_err("conflict with enable suffix");
        assert!(err.contains("irq_en"), "{err}");
    }

    #[test]
    fn test_duplicated_field() {
        // Same field name in the same register must be rejected
        let err = parse_rif("dup_field", "      - reg0 : \"Register\"\n        - fa = 0 3:0 \"Field A\"\n        - fb = 0 7:4 \"Field B\"\n        - fa = 0 11:8 \"Field A again\"\n")
            .expect_err("Duplicated field in a register should be an error");
        assert_eq!(err.kind, RifErrorKind::Duplicated);
        assert!(err.txt.contains("fa") && err.txt.contains("reg0"), "{}", err.txt);
        // Same field name in different registers is fine (checked later if registers are in the same group)
        parse_rif("uniq_field", "      - reg0 : \"Register\"\n        - fa = 0 3:0 \"Field A\"\n      - reg1 : \"Register\"\n        - fa = 0 3:0 \"Field A\"\n")
            .expect("Same field name in different registers should be accepted");
    }
}
