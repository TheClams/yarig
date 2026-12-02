use crate::rifgen::{
    Context, InterruptClr, InterruptPropTuple, InterruptTrigger, RegArrayKind, RegDef, ResetValP, Width,
};

use winnow::{
    ascii::{space0, Caseless}, combinator::{alt, delimited, opt, preceded, terminated, unordered_seq}, error::StrContext, Parser
};

use super::{array_size, identifier, scoped_identifier, item_start, quoted_string, reset_val, val_u8_or_param, ws, Res, ResF};

/// Parse the array size of a register: `[size]` (array folded into the fields) or `{size}` (array of register instances).
/// Spaces are allowed before and inside the brackets
pub fn reg_array_size<'a>(input: &mut &'a str) -> Res<'a, (Width, RegArrayKind)> {
    alt((
        array_size.map(|w| (w, RegArrayKind::Fold)),
        delimited((space0, "{", space0), val_u8_or_param, (space0, "}"))
            .map(|w| (w, RegArrayKind::Inst))
            .context(StrContext::Label("array size")),
    ))
    .parse_next(input)
}

// Register declaration format is the following
// - reg_name[array_size] : (group_name) "register description"
// where the array size, (group_name) and description are optional
// The array size uses square bracket for an array folded into the fields, or curly bracket for an array of register instances
fn reg_decl_l<'a>(input: &mut &'a str) -> Res<'a, RegDef> {
    let name = identifier(input)?;
    let array = opt(reg_array_size).parse_next(input)?;
    ws(":").parse_next(input)?;
    let group_name = opt(delimited("(", scoped_identifier, ")")).parse_next(input)?;
    let desc = opt(quoted_string).parse_next(input)?;
    let (array_size, array_kind) = match array {
        Some((size, kind)) => (Some(size), kind),
        None => (None, RegArrayKind::default()),
    };
    let mut r = RegDef::new(name, group_name, array_size, desc.unwrap_or_default());
    r.array_kind = array_kind;
    r.src.has_inline_desc = desc.is_some();
    Ok(r)
}

pub fn reg_decl(input: &str) -> ResF<'_, RegDef> {
    reg_decl_l.parse(input)
}

pub fn reg_incl_or_decl<'a>(input: &mut &'a str) -> Res<'a, Context> {
    alt((
        preceded(opt("-"), ws("include")).value(Context::Include),
        ws("-").value(Context::Registers),
    )).context(StrContext::Label("register declaration"))
    .parse_next(input)
}

pub fn reg_properties<'a>(input: &mut &'a str) -> Res<'a, Context> {
    terminated(
        alt((
            alt((
                alt((ws("description"),ws("desc"))).value(Context::Description),
                ws("enable.description").value(Context::DescIntrEnable),
                ws("mask.description").value(Context::DescIntrMask),
                ws("pending.description").value(Context::DescIntrPending),
                ws("info").value(Context::Info),
                ws("wrPulse").value(Context::RegPulseWr),
                ws("rdPulse").value(Context::RegPulseRd),
                ws("accPulse").value(Context::RegPulseAcc),
            )),
            alt((
                ws("clock").value(Context::HwClock),
                ws("hwReset").value(Context::HwReset),
                ws(Caseless("clkEn")).value(Context::HwClkEn),
                ws("clear").value(Context::HwClear),
                ws("lock").value(Context::HwLock),
                ws("hidden").value(Context::Hidden),
                alt((ws("disabled"),ws("disable"))).value(Context::Disabled),
                ws("reserved").value(Context::Reserved),
                ws("optional").value(Context::Optional),
            )),
            alt((
                ws("externalDone").value(Context::ExternalDone),
                ws("external").value(Context::External),
                ws("interrupt").value(Context::Interrupt),
                ws("alt").value(Context::InterruptAlt),
                terminated(identifier,".").map(|v| Context::PathStart(v.to_owned())),
            )),
        )),
        opt(alt((ws(":"), ws("="), space0))),
    )
    .context(StrContext::Label("register property"))
    .parse_next(input)
}

pub fn intr_desc<'a>(input: &mut &'a str) -> Res<'a, Context> {
    terminated(
        alt((
            ws("enable.description").value(Context::DescIntrEnable),
            ws("mask.description").value(Context::DescIntrMask),
            ws("pending.description").value(Context::DescIntrPending),
            ws("enable.desc").value(Context::DescIntrEnable),
            ws("mask.desc").value(Context::DescIntrMask),
            ws("pending.desc").value(Context::DescIntrPending),
        )),
        opt(alt((ws(":"), ws("="), space0))),
    )
    .context(StrContext::Label("interrupt description"))
    .parse_next(input)
}

pub fn reg_properties_or_item<'a>(input: &mut &'a str) -> Res<'a, Context> {
    alt((
        reg_properties,
        item_start,
    )).parse_next(input)
}

// Interrupt properties are : high|low|rising|falling|edge [rclr|wclr|w0clr|w1clr|hwclr] [en[=valEnable]] [mask[=valMask]] [pending] [toggle] [status=suffix]`
pub fn reg_interrupt_trigger<'a>(input: &mut &'a str) -> Res<'a, InterruptTrigger> {
    alt((
        ws("high").value(InterruptTrigger::High),
        ws("low").value(InterruptTrigger::Low),
        ws("rising").value(InterruptTrigger::Rising),
        ws("falling").value(InterruptTrigger::Falling),
        ws("edge").value(InterruptTrigger::Edge),
    ))
    .context(StrContext::Label("register interrupt trigger"))
    .parse_next(input)
}

pub fn reg_interrupt_clr<'a>(input: &mut &'a str) -> Res<'a, InterruptClr> {
    alt((
        ws("rclr").value(InterruptClr::Read),
        ws("wclr").value(InterruptClr::Write1),
        ws("w1clr").value(InterruptClr::Write1),
        ws("w0clr").value(InterruptClr::Write0),
        ws("hwclr").value(InterruptClr::Hw),
    ))
    .context(StrContext::Label("register interrupt clear"))
    .parse_next(input)
}

pub fn reg_interrupt_en<'a>(input: &mut &'a str) -> Res<'a, ResetValP> {
    alt(("enable", "en"))
        .context(StrContext::Label("register interrupt enable"))
        .parse_next(input)?;
    preceded("=", reset_val)
        .parse_next(input).or_else(|_| Ok(ResetValP::Unsigned(0)))
}

pub fn reg_interrupt_mask<'a>(input: &mut &'a str) -> Res<'a, ResetValP> {
    "mask".context(StrContext::Label("register interrupt mask")).parse_next(input)?;
    preceded("=", reset_val).parse_next(input).or_else(|_| Ok(ResetValP::Unsigned(0)))
}

/// Name suffix of the interrupt status register: `status=<suffix>`
pub fn reg_interrupt_status<'a>(input: &mut &'a str) -> Res<'a, String> {
    "status".context(StrContext::Label("register interrupt status")).parse_next(input)?;
    preceded(ws("="), identifier)
        .map(|s: &str| s.to_owned())
        .context(StrContext::Label("register interrupt status suffix"))
        .parse_next(input)
}

pub fn reg_interrupt_perm<'a>(input: &mut &'a str) -> Res<'a, InterruptPropTuple> {
    unordered_seq!((
        opt(ws(reg_interrupt_trigger)),
        opt(ws(reg_interrupt_clr)),
        opt(ws(reg_interrupt_en)),
        opt(ws(reg_interrupt_mask)),
        opt(ws("pending").value(true)),
        opt(ws("toggle").value(true)),
        opt(ws(reg_interrupt_status)),
    ))
    .context(StrContext::Label("register interrupt property"))
    .parse_next(input)
}

pub fn reg_interrupt<'a>(input: &mut &'a str) -> Res<'a, InterruptPropTuple> {
    let mut info = reg_interrupt_perm(input)?;
    let mut r_tmp;
    let mut cont;
    for _ in 0..4 {
        r_tmp = reg_interrupt_perm(input)?;
        cont = false;
        // Update main info structure for each none
        if r_tmp.0.is_some() {
            info.0 = r_tmp.0;
            cont = true;
        }
        if r_tmp.1.is_some() {
            info.1 = r_tmp.1;
            cont = true;
        }
        if r_tmp.2.is_some() {
            info.2 = r_tmp.2.clone();
            cont = true;
        }
        if r_tmp.3.is_some() {
            info.3 = r_tmp.3.clone();
            cont = true;
        }
        if r_tmp.4.is_some() {
            info.4 = r_tmp.4;
            cont = true;
        }
        if r_tmp.5.is_some() {
            info.5 = r_tmp.5;
            cont = true;
        }
        if r_tmp.6.is_some() {
            info.6 = r_tmp.6;
            cont = true;
        }
        if !cont {
            break;
        }
    }
    Ok(info)
    // Ok(InterruptInfo::new(name,info))
}

pub fn reg_pulse_info<'a>(input: &mut &'a str, reg_clk: &str, init: bool) -> Res<'a, String> {
    let is_reg = alt((
        ws("reg").value(true),
        ws("comb").value(false),
        space0.value(init),
    ))
    .context(StrContext::Label("register pulse (reg/comb)"))
    .parse_next(input)?;
    if let Some(name) = opt(identifier).parse_next(input)? {
        Ok(name.to_owned())
    } else if is_reg {
        Ok(reg_clk.to_owned())
    } else {
        Ok("".to_string())
    }

}

#[cfg(test)]
mod tests_parsing {
    use super::*;
    use crate::rifgen::{InterruptDesc, InterruptInfo, RegArrayKind, ResetValP, Width};

    #[test]
    fn test_reg_decl_array() {
        let expected = reg_decl("reg_arr[4] : \"Description\"").unwrap();
        assert_eq!(expected.array, Width::Value(4));
        // Spaces between the register name and the array size must be accepted
        assert_eq!(reg_decl("reg_arr [4] : \"Description\"").unwrap(), expected);
        assert_eq!(reg_decl("reg_arr  [ 4 ]: \"Description\"").unwrap(), expected);
        assert_eq!(reg_decl("reg_arr [4]: \"Description\"").unwrap(), expected);
    }

    #[test]
    fn test_reg_decl_array_kind() {
        // Square brackets: array folded into the fields (default)
        let r = reg_decl("reg_arr[4] : \"Description\"").unwrap();
        assert_eq!((r.array.clone(), r.array_kind), (Width::Value(4), RegArrayKind::Fold));
        // Curly brackets: array of registers instances
        let r = reg_decl("reg_arr{4} : \"Description\"").unwrap();
        assert_eq!((r.array.clone(), r.array_kind), (Width::Value(4), RegArrayKind::Inst));
        assert_eq!(reg_decl("reg_arr {4} : \"Description\"").unwrap(), r);
        assert_eq!(reg_decl("reg_arr  { 4 }: \"Description\"").unwrap(), r);
        // Parameter as size
        let r = reg_decl("reg_arr{$NB} : (grp) \"Description\"").unwrap();
        assert_eq!((r.array.clone(), r.array_kind), (Width::Param("NB".to_owned()), RegArrayKind::Inst));
        // No array: default kind
        let r = reg_decl("reg_single : \"Description\"").unwrap();
        assert_eq!((r.array.clone(), r.array_kind), (Width::Value(0), RegArrayKind::Fold));
        // Mismatched or incomplete brackets are rejected
        assert!(reg_decl("reg_arr{4] : \"Description\"").is_err());
        assert!(reg_decl("reg_arr[4} : \"Description\"").is_err());
        assert!(reg_decl("reg_arr{4 : \"Description\"").is_err());
        assert!(reg_decl("reg_arr{} : \"Description\"").is_err());
    }

    #[test]
    fn test_reg_decl_array_fmt() {
        // Declaration is reproduced with the same kind of bracket
        for decl in [
            "- reg_single : \"Description\"",
            "- reg_arr[4] : \"Description\"",
            "- reg_arr{4} : \"Description\"",
            "- reg_arr{$NB} : (grp) \"Description\"",
            "- reg_arr[$NB] : (pkg::grp) \"Description\"",
        ] {
            let r = reg_decl(decl.strip_prefix("- ").unwrap()).unwrap();
            assert_eq!(r.fmt_decl(""), decl);
        }
    }

    #[test]
    fn test_interrupt() {
        assert_eq!(
            InterruptInfo::new("",reg_interrupt(&mut "edge w1clr enable=0x1337 mask=0xCAFE pending").unwrap()),
            InterruptInfo {
                name: "".to_owned(),
                trigger: InterruptTrigger::Edge,
                clear: InterruptClr::Write1,
                description: InterruptDesc::default(),
                enable: Some(ResetValP::Unsigned(0x1337)),
                mask: Some(ResetValP::Unsigned(0xCAFE)),
                pending: true,
                toggle: false,
                status: None,
            }
        );
        assert_eq!(
            InterruptInfo::new("event",reg_interrupt(&mut "high mask pending en=0xCAFE hwclr").unwrap()),
            InterruptInfo {
                name: "event".to_owned(),
                trigger: InterruptTrigger::High,
                clear: InterruptClr::Hw,
                description: InterruptDesc::default(),
                enable: Some(ResetValP::Unsigned(0xCAFE)),
                mask: Some(ResetValP::Unsigned(0)),
                pending: true,
                toggle: false,
                status: None,
            }
        );
        // Check default values
        assert_eq!(
            InterruptInfo::new("intr",reg_interrupt(&mut "en").unwrap()),
            InterruptInfo {
                name: "intr".to_owned(),
                trigger: InterruptTrigger::High,
                clear: InterruptClr::Read,
                description: InterruptDesc::default(),
                enable: Some(ResetValP::Unsigned(0)),
                mask: None,
                pending: false,
                toggle: false,
                status: None,
            }
        );
    }

    #[test]
    fn test_interrupt_toggle() {
        // toggle can be placed anywhere in the property list
        for line in [
            "rising en=0x13 mask=0x37 pending w1clr toggle",
            "toggle rising w1clr en=0x13 mask=0x37 pending",
            "rising w1clr toggle en=0x13 mask=0x37 pending",
        ] {
            let mut l = line;
            let info = InterruptInfo::new("", reg_interrupt(&mut l).unwrap());
            assert!(l.trim().is_empty(), "unparsed '{l}' in '{line}'");
            assert!(info.toggle, "{line}");
            assert_eq!(info.trigger, InterruptTrigger::Rising, "{line}");
            assert_eq!(info.clear, InterruptClr::Write1, "{line}");
            assert_eq!(info.enable, Some(ResetValP::Unsigned(0x13)), "{line}");
            assert_eq!(info.mask, Some(ResetValP::Unsigned(0x37)), "{line}");
            assert!(info.pending, "{line}");
        }
        // Not set by default, nor when only the other properties are given
        assert!(!InterruptInfo::new("", reg_interrupt(&mut "rising w1clr").unwrap()).toggle);
        assert!(!InterruptInfo::new("", reg_interrupt(&mut "en").unwrap()).toggle);
    }

    #[test]
    fn test_interrupt_status() {
        // status can be placed anywhere in the property list
        for line in [
            "rising en=0x13 mask pending w1clr status=st",
            "status=st rising w1clr en=0x13 mask pending",
            "rising w1clr status = st en=0x13 mask pending",
        ] {
            let mut l = line;
            let info = InterruptInfo::new("", reg_interrupt(&mut l).unwrap());
            assert!(l.trim().is_empty(), "unparsed '{l}' in '{line}'");
            assert_eq!(info.status.as_deref(), Some("st"), "{line}");
            assert_eq!(info.trigger, InterruptTrigger::Rising, "{line}");
            assert_eq!(info.clear, InterruptClr::Write1, "{line}");
            assert_eq!(info.enable, Some(ResetValP::Unsigned(0x13)), "{line}");
            assert!(info.mask.is_some() && info.pending, "{line}");
        }
        // Not set by default
        assert_eq!(InterruptInfo::new("", reg_interrupt(&mut "rising w1clr en").unwrap()).status, None);
        // A value is mandatory
        let mut l = "rising status";
        reg_interrupt(&mut l).unwrap();
        assert_eq!(l.trim(), "status", "status without value is not consumed");
    }
}
