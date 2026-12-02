# Change Log

## [0.28.2]

### Added
  - The status suffix of an interrupt can now be set in the interrupt property with `status=name` along with the en/mask/pending settings.

### Fix
  - Software Trait: option to remove disabled register and skip entirely registers with only disabled/hidden field
  - JSON: 
    * skip disabled register when public 
    * Add missing escape character when backslah is used in description
  - Fix manual instance of `alt` interrupt nor working properly.
  - Parser: rifmux group no longer leak between files

## [0.28.1]

### Fix
  - JSON:
    * now properly respect the hidden/reserved settings
    * Add a register reset value (allows to always know the full register reset even when field are hidden)
  - SVD/IP-XACT: now properly respect the reserved flag for the field naming
  - Doc Trait:
    * Remove description and enum details for reserved fields when public falg is set
    * Interrupt derived register (enable/mask/pending) now inherit the field hidden/reserved/disable property of the main register.

## [0.28.0]

### Changed
  - Doc: Top Rifmux summary table now sorted by address. Trait method `add_rifmux_entry` now split into `collect_rifmux_rows` and `write_rifmux_entry`

### Fix
  - Generate warning when using empty group in a RifMux
  - Parameters:
    * using more than one hierarchy level to set the value of a parameter is now properly supported
    * Avoid parameter name collisions between the top and a sub-level RifMux

## [0.27.1]

### Added
  - New limit kind: "Skip"
    * an invalid write is dropped without raising an access error on the bus.
    * syntax: a field limit accepts the option `kind=<hardware|skip|assert|uvmerror|disabled>` to override per field how the limit is implemented in RTL.
    A field with an explicit `kind` is not affected by the `force_limit` setting.
    * syntax: the bypass signal of a limit is now declared with `bypass=<signal>` (a signal name alone is still accepted for backward compatibility).
    * Config: values of `limit` and `force_limit` are case-insensitive and accept aliases (`hw`, `sim`, `uvm`, `none`, ...) in the configuration file, as already done on the command line.
  - New RIF property `outputs: reject` adding an output structure (`t_<rif>_reject`, port `rif_reject`) with one bit per field limit checked in hardware, to report a rejected write (silently or with an access error).

### Fix
  - RTL: `limit = "Disabled"` now really disables the checks (an assertion was generated).
  - RTL: the limit of the elements of a field array was checked with a signal name which was not declared (e.g. `reg_field__check` instead of `reg_field0__check`).
  - RTL: `force_limit` is now consistently applied to enum fields which also have a `limit` property (unless they define a `kind`): the hardware check was already forced, but the simulation assert/UVM kind came from the `limit` setting.


## [0.27.0]

### Added
  - Syntax: the reset value of a field can be overridden in the register instance with a list `{v0,v1,...}`, e.g. `field.reset = {0,1,2,3}`.
    The list gives one value per element of a field array and/or one value per register of an array of registers,
    following the same rules as in the field definition.
    A list on explicit elements of a field array (`field[1].reset = {1,2}`) is rejected.
  - Interrupt can now be declared with a `toggle` flag: this changes the RTL generation to use a toggle mechanism
    for set and clear to handle cases where hardware and software clock are gated with a different logic.
    Without a toggle approach, the clear is ignored if the hardware clock is not enabled.

### Fix
  - Python: the `init` argument of a register constructor was dropped (applied before the fields were created), so `get_value()` returned the field class defaults instead of the register reset value, e.g. for registers of an array with different resets. It is now applied at the end of the generated constructor.
  - Description: the formula syntax `${2*i+1}` described in the documentation is now supported (only `$(2*i+1)` was); a malformed formula is left unchanged instead of crashing
  - Override of a field array in the register instance: the name of the field without index now applies to all elements (it was only applied to the first element). This concerns every field property (reset, description, disable, limit, ...).

## [0.26.3]

### Added
  - Syntax: register declared as array with curly bracket `reg{N}` defines an array of register instances (an array of structures in hardware) rather than an array folded into the fields (`reg[N]`).
    Works with `instances: auto`, and a field reset value can be a list with one value for each instance.
    Fields can be arrays, with a reset list either shared by all instances or with one sub-list per instance.

### Fix
  - Register array in the instance: `$i` in the description of a field is now the index of the register (it was always 0)
  - Register array in the instance with a field array: the elements of the field array are now numbered inside each register (generated RTL was using out-of-range indexes for the registers after the first)
  - Parser: support spaces before/inside array size for register and field
  - Parser: reject a list of reset values on a field which is not an array (only the first value was used)

## [0.26.2]
### Added
  - Option to control suffix of interrupt register (status/enable/mask/pending):
    `[interrupt]` table with `status`, `enable`, `mask` and `pending` keys in the configuration, or `--interrupt_status`, `--interrupt_enable`, `--interrupt_mask` and `--interrupt_pending` on the command-line.
    Defaults are unchanged (no suffix for status, `en`, `mask` and `pending`).

### Fix
  - HDL generator: signe reset valud in hexa now have the proper number of nibble

## [0.26.1]
### Added
  - Syntax: `optional` property of a field (definition or instance override) now supports a generic: `optional: $GEN` enables the field when the generic is not 0.
    The condition must be the generic alone and is not supported for password, counter or partial field.
    Documentation generators add a note on the field (or tell it is disabled when the generic value is provided by `--doc_generics`).

### Fix
  - Various fix around the optional feature:
    * was previously only working at instance level, not deifnition level
    * In RTL, optional now use the more general condition GEN != 0 instead of GEN == 1
    * Disabled RO field now behaves like optional field: evaluate to reset value (as stated by documentation)
  - RTL: missing enum cast of the reset value assigned to the `__next` signal (and field signal for external register) of a field disabled by a generic or beyond a generic array size.

## [0.26.0]

### Added
  - Rifmux: `enable` property on a rifmux, a group or a RIF instance to gate the access to RIF instances with an external signal.
    Add a `t_<rifmux>_en` structure in the rifmux package and a `rifmux_en` input on the rifmux (and riftop) which is and-ed with the RIF instance interface enable.
  - Suffix: can now be applied to the RIF type name used in the documentation
    * New flags `doc` (type name and file name of the documentation) and `doc_type` (type name only) on a suffix, e.g. `suffix: ctrl(alt,pkg,doc_type)` in a rifmux or `doc_type = true` in `[suffixes.<rif>]`
    * New option `suffix_targets` (configuration) / `--suffix_targets` (command-line) to select the artifacts on which suffixes are applied:
      `rtl` (module and package), `rtl_type`, `rtl_pkg`, `doc` (file and type name), `doc_file`, `doc_type`, `sw` and `sim`.

### Changed
  - Option `suffix_rtl_only` is deprecated: it is equivalent to `suffix_targets = ["rtl_type"]`. It is still supported, and `suffix_targets` has priority when both are set.
  - RAL: the RIF file included by a rifmux RAL now uses the same name as the generated file when a suffix is set (previously depended on the suffix `pkg` flag).

### Fix
  - RTL: when a rifmux instantiates the same RIF type several times with different suffixes, each variant is now generated (only the first one was before),
    and the riftop instantiates the suffixed module. The variants share the same package unless the suffix has the `pkg` flag.

### Migration guide (for projects using yarig as a library)
Applications built on the library (custom generators, custom CLI) should check the following points:
  - `RifFieldInst` has a new field `optional: Option<String>` (name of the generic controlling the field). Generators can use it to flag the field as conditional.
  - `RifList::new(rifmux, deep)` and `RifList::scan(...)` now take a `target: Option<SuffixTarget>`: instances of the same RIF type are merged unless a suffix gives them a different name for this target.
    Pass `None` to keep the previous behavior (always merge by type name), which is what the software generators (C, Python, RAL, ...) must still use since the names inside the generated files do not depend on the suffix.
    Pass `Some(SuffixTarget::DocType)` for documentation, or `Some(SuffixTarget::RtlType)` for RTL, to generate one entry per variant.
  - `RifInst::name(is_pkg)` is kept but is only a shortcut for `name_for(SuffixTarget::RtlPkg)` (`true`) or `name_for(SuffixTarget::Sw)` (`false`).
    Use `RifInst::name_for(target)` to state which artifact the name is used for, and so that it follows the `suffix_targets` selection:
    | Name used for | Target |
    |---|---|
    | RTL module (and file) | `SuffixTarget::RtlType` |
    | RTL package (and file), or reference to it | `SuffixTarget::RtlPkg` |
    | File name of a documentation output, or link to it | `SuffixTarget::DocFile` |
    | RIF type name displayed in a documentation | `SuffixTarget::DocType` |
    | File name of a software output (C, Python, SVD, IP-XACT, ...), or `#include` of it | `SuffixTarget::Sw` |
    | File name of a simulation output (RAL) | `SuffixTarget::Sim` |
  - Generators relying on the default `GeneratorBase::filename_rif()` get the target from the new field `GeneratorBaseSetting::suffix_target` (default `SuffixTarget::Sw`).
    `YarigCfg::gen_all()` sets it automatically for the built-in targets (see `RifGenTarget::suffix_target()`).
    A custom target generated outside of `gen_all()` (e.g. from the `main()` of an application) should set it on its setting when it is not a software output.
  - `Comp::set_suffixes()` is removed: the suffix is not enabled/disabled per target anymore, it is resolved once at compilation from `suffix_targets` and the flags of each suffix.
  - `Comp::compile()` is unchanged (default targets), use `Comp::compile_with_targets()` to provide a `SuffixTargets`, built with `SuffixTargets::from_sel()`, or `YarigCfg::get_suffix_targets()`.
    `RifmuxInst::build()` has a new `targets` argument.
  - `SuffixInfo` has new fields (`doc`, `doc_type`, `targets`): code building it with a struct literal should add `..Default::default()` or use `SuffixInfo::new()` followed by `with_doc()`.
    `YarigCfg` (field `suffix_targets`) and the command-line `RifGenArgs` (option `suffix_targets`) also have a new field.

## [0.25.2] - 2026-09-26

### Added
  - Lock supported at register level, locking all field in the register

### Fix
  - lock without name is supported (as docuemented)
  - Trait HW: support lock for fields in a register array

## [0.25.1] - 2026-09-10

### Added
  - Check field bit position is valid (MSB>=LSB)

### Fix
  - Trait SW: option INTR_VARIANT_DECL does not generate anymore declaration for alt interrupt

## [0.25.0] - 2026-07-31

### Added
  - Update parser and internal structure to allow edition of the source:
    * Parser now track source line number of RIF property
    * Add to_rif() method to many struct to produce proper RIF syntax
    * Description (both private and public) can now easily be set programatically

### Fix
  - Trait SW: option INTR_VARIANT_DECL does not generate anymore declaration for alt interrupt

## [0.24.7] - 2026-07-31

### Fix
  - RTL: fix access error generation on optional fields with restricted access (RO/WO or limit)

## [0.24.6] - 2026-07-30

### Fix
  - RTL: Fix case of external register with restricted access (RO/WO/field limit)

## [0.24.5] - 2026-07-21

### Fix
  - RTL: Fix case of register clear with no fields written by hardware
  - VHDL: Fix syntax when using register clear without clock enable

## [0.24.4] - 2026-07-20

### Added
  - Syntax: now supports multiple reset definition (one per clock SW or HW)
    * should now also handle defining reset before clock
    * If defining more reset/clear/enable than clock default to last defined clock

## [0.24.3] - 2026-07-13

### Added
  - RTL: support different reset per register in a register group

### Fix
  - RTL: fix inconsistent naming between SV/VHDL bridge for UAUX
  - VHDL: remove clk/rst_n port on APB bridge instance (not in the bridge anymore)

## [0.24.2] - 2026-07-06

### Fix
  - RTL: fix package name when suffix is enabled on the package

## [0.24.1] - 2026-06-24

### Fix
  - SystemVerilog parser now ignore properly macro definition before module declaration
  - Bridge path handling: fix relative path case and setting via command-line
  - Custom bridge: bind parameters other than ADDR_W/DATA_W
  - Fix handling of multiple clock when occuring after an interface defintion to APB

## [0.24.0] - 2026-06-23

### Added
  - Support for custom bridge to rif_if
  - Support for multiple software clock definition (might be needed by some bridges)
  - Parser: "limit" now support "external" to indicate that the the limit check logic is external to the RIF

### Fix
  - Parser: now check enum value verus field width (only for non generic/parameter width)
  - APB Bridge: remove clk/rst_n from connection (does not exists in the new bridge version)

## [0.23.3] - 2026-06-16

### Fix
  - Generator RTL: fix condition to handle generic field width or generic array size
  - Generator AsciiDoc: Add config option to add unbreakable to table

## [0.23.2] - 2026-05-28

### Fix
  - Generator RTL: fix rifmux top generation when the Rifmux does not use a bridge for the interface

## [0.23.1] - 2026-05-17

### Fix
  - Generator Doc: fix link for fields details of derived interrupts registers (mask/enable/pending)

### Added
  - Option doc_generics (both config file and command-line) to set generics value in documentation

### Changed
  - Assets: optimized APB bridge (remove extra clpck cycle in write)
  - Parser: Warning message when ignoring end-of-line characters in interrupt definition now also include the RIF name and line number

## [0.23.0] - 2026-05-17

### Added
  - Generator HW:
    * Support generics in field length and array depth: field length/depth is decided by max value, but MSBs above the parameter value are forced to 0 (suppose synthesis will properly simplify it)
    * New option "rifmux_pipe_invalid" to add a pipe level to the generation of invalid address flag when no RIF is selected. Allows to relax timing constraint on this signal.
    * Update APB bridge to remove unnecessary wait cycle for write access
  - Generator RAL: new option "--ral_force_base" allows to force base class of derived register to still use uvm_reg

## [0.22.3] - 2026-05-08

### Fix
  - Generator C: top prefix propagates to sub-level

## [0.22.2] - 2026-05-05

### Added
  - Syntax: parameters value in a a RIF instance can now use parameters name defined in the RIF Mux
  - Generator C: option to set the top prefix used in pointer macro (prefix_top_ptr in the config file)

## [0.22.0] - 2026-04-25

### Fix
  - Generator HW:
    * Fix interrupt_en field array
    * Fix interrupt_en/mask decode signal not being declared in some conditions
  - CLI: argiment py_class was ignored
  - Parameter override through config file or command-line now functionnal for rifmux

### Added
  - Add warning when finding extra character after a registter interrupt definiion (likely wrong format)
  - Add optional address offset in documentation generator (`doc_base_offset` in config file or at command-line)
  - CLI: parameters value can now be given in hexa (0x..) or binary (0b..) format

### Internal
  - GeneratorBaseSetting now created based on the config structure to avoid long list of argument
  - Generator: all methods now use a `RifGenError` type instead of a `Box<dyn Error>`

## [0.21.8] - 2026-04-21

### Fix
  - Generator C: Field MASK now unsigned to avoid warning/error after large bit shift by POS


## [0.21.7] - 2026-04-01

### Added
  - TraitDoc: Add option to skip RIF/RIFMux title. Configuration only enabled for AsciiDoc at the moment (wither in toml skip=... or CLI --skip rif_title)

### Fix
  - Command line option --c_base_addr_name was ignored


## [0.21.6] - 2026-03-25

### Added
  - Support manual instances of register defined array

## [0.21.5] - 2026-03-21

### Fix
  - Generator doc: fix field description when inside a register array
  - Parser now detects when a register name is using reserved HDL keyword which would lead to compilation error

### Internal
  - Update all dependencies: winnow 1.0 improve slightly compile times


## [0.21.4] - 2026-03-09

### Fix
  - Generator HW: Fix interrupt field array


## [0.21.3] - 2026-03-07

### Fix
  - Generator C: Fix address definition in rifmux when rif instance is part of a group

### Internal
  - RifContext now save also the group address


## [0.21.2] - 2026-02-23

### Added
  - Generator SW: Add FIELD_ARRAY option
    The option allows to handle case where the target support field array
    Default behavior (option set to false) is to split the array into individual element with suffix \_i


## [0.21.1] - 2026-02-23

### Fixed
  - Generator HDL (SV/VHDL): fix generic bit width when max value is a power of 2


## [0.21.0] - 2026-02-23

### Changed
  - TraitSw: write_field_decl now has an optional register instance reset value, allowing to reconstruct properly the field reset value if needed
  - Width/Description: Avoid panic when using unknown parameter in width
  - Check for conflicting name between generics and parameters


## [0.19.2] - 2026-01-07

### Added
  - TraitSw: new static option INTR_VARIANT_DECL to generate register declaration for each interrupt variant (mask, enable, pending)

### Internal
  - Page: now provides iterator on all instances of a given type


## [0.19.1] - 2025-12-25

### Added
  - Syntax: improved address handling
    * support parameters for register instance address
    * support address override when in auto-instance mode
  - SV: support RtlLimit::UvmError


## [0.19.0] - 2025-12-16

### Added
  - Syntax: add `optional_acc` to register and register instance to control access on disabled register
  - Option (in config file or as command-line argument) to change field limit to assert, and force limit on all enums (either hardware check or assert)

### Changed
  - JSON: Add number of fractional bit when non-null

### Fixed
  - Field Description:
    * Add missing interpolation on single field part of register array
    * Python : Use field base description when part of register array
  - Hardware: fix width extraction of generic range (could be too large by one)

### Internals
  - GenericRange now uses u16 instead of u8.


## [0.18.1] - 2025-11-19

### Fixed
  - RTL: missing generic declaration in rifmux



## [0.18.0] - 2025-10-30

### Added
  - Syntax: support for optional component instance in a rifmux with parameter or generic

### Internals
  - Increase MSRV to 1.88 and refactor code using let chains


## [0.17.3] - 2025-10-17

### Fixed
  - Python: Add missing escape in description for double-quote

### Added
  - Add Rust documentation, embedding the already existing markdown


## [0.17.2] - 2025-10-17

### Added
  - Python:
    * option to add `__init__.py` file in the output directory
    * option to set path for the regmap.py file (containing base python class)
  - Configuration: option to over-ride default output path of locals. For example: local = ["module1*=../sim"]

### Changed
  - Python: use triple double-quote instead of single quote for docstring

### Fixed
  - RAL: fix interrupt enable/mask/pending access


## [0.17.1] - 2025-10-15

### Fixed
  - Software Generator: fix address for block inside groups
  - Python:
    * Fix handling of fields arrays (missing position and reset value)
    * change some spacing to be PEP8 compliant


## [0.17.0] - 2025-10-14

### Added
  - Configuration:
    * Support "subdir" for target which can split their output in multiple file to ssave generated sub-file in a subdirectory.
      The subdir can be provided at command-line level, at the top configuration file level or inside the target section of the configuration file
    * Support a json section with gen_inc, local and subdir settings
    * Support option "auto-legacy" (both toml and command-line) to force the interrupt order to have mask before enable when automatic instance mode is enabled
  - Fixed:
    * JSON: escape double-quote in description


## [0.16.2] - 2025-10-10

### Fixed
  - Python: incorrect import in top rifmux


## [0.16.1] - 2025-08-21

### Changed
  - Configuration:
    * All target specific configuration now forbid used of unknown field (allow to catch typo)
    * Independent casing configuration are now possible for HTML, MIF, ADoc and LaTeX


## [0.16.0] - 2025-08-02

### Changed
  - Syntax: Support non-array field inside register array definition. This is equivalent to have multiple register with partial field.
  - Description:
    * New placeholder $[] to support the new partial field syntax
    * Improved handling of placeholder $i depending on context (for example: fully removed when describing the whole array and not an element)


## [0.15.1] - 2025-07-27

### Changed
  - Syntax: when a field array is defined into a register array and the field reset length is bigger than the field array but smaller than the product, then it defined the total field array


## [0.15.0] - 2025-07-20

### Added
  - Syntax: register/field array index now support comma separated and/or range index (like `[0:3,7]`)
  - Generics:
    * support generics for optional register instance
    * Generic can now be defined as a simple boolean
  - Doc Trait: if a field in an array is disabled for some indexes, there is now added description about it.
  - Hardware Trait: add option const_reg and const_field to add some constants in the package
    such as address, field reset/position

### Changed
  - Move command line arguments parsing in its own module to allow re-use by third-party

### Fixed
  - Generics: the address error signal was inverted


## [0.14.1] - 2025-07-18

### Fixed
  - Hardware: Generic was not use in the port declaration

### Added
  - Documentation on all diferent target output


## [0.14.0] - 2025-07-17

### Added
  - Support generics in array size instance
  - Generics definition now supports an optional description
  - Add new command-line argument "--check" to only run compilation (no generator called)

### Fixed
  - Override: for register array, indexed and default override are now merged (previously default was fully ignored even without indexed override)
  - Hardware:
    * Handle case of field ro, with hardware rw without any write modifier (i.e. direct feedback of hardware of hardware)
    * Handle limit in register arrays
    * Fix missing check signal declaration when limit is part of field override only


## [0.13.2] - 2025-07-04

### Fixed
  - VHDL: fix definition of arrays (need to be at the end, after struct definitions) and type of local register array


## [0.13.1] - 2025-07-01

### Added
  - Check enum value are unique and fit inside the field

### Fixed
  - Latex: changed reference name of field array to avoid handling of special character []
  - Doc Trait: fix missing suffix of interrupt register reference label


## [0.13.0] - 2025-06-24

### Added
  - Enum can now have an optional floating point representation (e.g. `- <name> = <val_int> (<repr_f64>) "desc"`)
    Python class use it to provide conversion to/from float.
  - Enum label now supported as reset value
  - Python : field representation has three format: `enum (int)` for enum kind, or `float (int)` for field with fractional bits or simply `int`

### Internals
  - Component enum now box the instances (RifInst/RifMuxInst): avoid large allocation stack.


## [0.12.2] - 2025-06-20

### Changed
  - Add check on overlapping register
  - Check field declaration syntax is correct
  - Check rifinstance address is in range of the rifmux address width

### Bug Fixes
  - Latex: fix handling of equations in descriptions
    * First character after a ^ or _ was deleted ...
    * Equation is now properly enclosed between $$ without any character escape


## [0.12.0] - 2025-06-15

### Added
  - Latex equation in description converted to MathML for HTML output


## [0.11.0] - 2025-05-25

### Added
  - Add parser for logical expression: this allows translation from verilog logical expression to VHDL seamlessly.
    Applies to register/field clear, and HwSet/HwClr/HwTgl/Lock

### Bug Fixes
  - HDL: Cleanup some remaining hard-coded rif interface field access
    (now uses proper ExprId so that it works in all HDL generator)
  - Fix clear generation: field setting now has precedence over register setting

### Bug Fixes
  - HDL: fix case where the decode signal was missing


## [0.10.2] - 2025-05-21

### Bug Fixes
  - HDL: fix case where the decode signal was missing

### Changed
  - RAL: use more accurate field access (clear on read, toggle, ...)


## [0.10.1] - 2025-05-06

### Bug Fixes
  - IpXact target: now passes validation at least for local RIF examples
    * Missing conversion to target IpXact
    * Fix various format changes for version 2022


## [0.10.0] - 2025-04-29

### Added
  - Description: support for private description.
    * Syntax is `description.hidden`
    * Description structure is now composed of two strings (public and private) which are concatenated when privacy is private.
      For public privacy on the public part of the description is returned
  - New setting local: When a file is included and its target must be generated (through the use of gen_inc setting)
    it is now possible to generate it relative to its RIF file rather the top file which included it.
    The local setting can be set at top and/or overridden directly in the target specific section.

### Changed
  - The get_output_path function now takes target rather than array of string as input.
    Old function is still available and was renamed as get_output_path_kd.
  - GeneratoreCore now include some basic RIF information available to all generator (like name, address/data width)


## [0.9.4] - 2025-04-23

### Bug Fixes
  - Trait HW:
    * Fix a few legacy usage of full path (if_rif.en) instead of proper LogicExpr
    * Fix rifmux file extension (was hard-coded to sv)
    * Fix RIF package filename call not properly flagged as package
    * Add new LogicExpr::CastFrom when an enum is used as bit vector (explicit conversion required in VHDL)
  - Fixes VHDL output: missing cast around enum, missing component declaration, RIFmux support, ...


## [0.9.2] - 2025-04-13

### Bug Fixes
 - Fix SV package not being generated anymore ...

### Added
 - VHDL Generator

### Changed
 - Update Trait HW: +/- logic expression now include a signed flag


## [0.9.1] - 2025-04-11

### Added
 - Add a register auto instance mode (auto-legacy) where order of the interrupt register is different (mask before enable)

### Bug Fix
 - Python: enumerated was potentially including a package name


## [0.9.0] - 2025-04-11

### Added
 - TraitHw: New generator trait to implement generator for hardware (SV/VHDL)
 - add_gen_core macro (in sub-crate yarig_macro): avoid some boilerplate code for generator:
   It add a core field to a struct and implement the GeneratorBase trait
 - C configuration can override the top gen_inc setting
 - Field limits can now uses parameter
 - Split option for HTML/ADoc/MIF: allow to split rifmux and the RIF output in different files

### Changed
 - Generator SV now use the TraitHw: this comes with significant change on the SV output
    since now all logic expression uses a common type and common output code
 - All generators now uses the new macro

### Internals
 - Add distinct type for resetVal (ReseltValP and ResetVal) before and after "compilation" to ensure all value are fully defined after compilation.


## [0.8.5] - 2025-04-03

### Changed
 - Python:
   * Field can noe return their enum class (function enum_kind())
   * Configuration: gen_inc can be defined in the py parameter to override top gen_inc
   * All field definition now have a docstring
   * Add iterator on rifs inside a peripheral
   * Add name to peripherals
   * Add function to find rif/register/field by name (e.g. my_top.by_name("rif.reg.field"))
   * Move flags inside reginfo and add function to get flags and readonly info for a register


## [0.8.4] - 2025-03-31

### Changed
 - Python: add enum definition and iterator over all registers


## [0.8.3] - 2025-03-19

### Changed
 - Now check field name are not using reserved keyword from SV, and optionnaly VHDL (if it is a target )
   An option allows to automatically rename the field by prepending an underscore.
 - Python: add a peripheral base address to its element
 - Latex: add missing sanitize call for register chapters


## [0.8.2] - 2025-03-14

### Added
 - MIF: options to control paragrah style and table dimension

### Bug Fixes
 - HTML: Fix some missing return line
 - Python: Fix output for version 3.10 (need to skip override decorator, not final)


## [0.8.1] - 2025-03-14

### Added
  - New output target: IP-XACT (still need some validation)
  - HTML: add option to specify an external css file
  - CLI option to specify directory for JSON (previously was using the more genric doc one)

### Changed
  - SW Trait: write_page_footer description argument now replace by reference to page to provide access to all the page properties


## [0.8.0] - 2025-03-13
### Added
  - Add possibility to specify a python version (support 3.10 to 3.12 currently)

### Changed
  - Generator doc (HTML, latex, Mif, adoc): display absolute address when possible
  - SystemVerilog: avoid declaring unused `__decode` signals

### Bug Fixes
  - JSON: add missing double quote in rifmux

### Internal
  - RifList: object now contains the list of all instance of rif with their name and address:


## [0.7.0] - 2025-03-10

### Changed
  - Configuration:
    * Support custom targets (silently ignored in the main)
    * Support override of HDL interface
    * New option "suffix_rtl_only" to add suffix only on RTL file
    * Casing is now configurable
    * Support specifying the filename in the output path for the top target
  - Generator HTML:
    * Enum description can be changed via CSS and by default is displayed with smaller font
    * Field description now has breaking line only after a dot or colon
    * A tooltip is displayed for reset value with a fractional number of bits,
      or when the field is part of a registered instantiated multiple times with different values
  - Syntax:
    * Setting a read access to a hardwrae field which already has write access promote it to RW
    * Alternate interrupt inherit all its property from the main interrupt

### Bug Fixes
  - Generator SV:
    * Fix issue with register declared as an array
    * Fix issue with only one external register inside a group
    * Fix registered pulse using clock enable
    * Change handling of field with clear and clk_en: both condition are split (might need to have an option allowing to have clear gated by the enable)
    * Fix some cases where the gen_include check was more restratictive than in other generators
    * Fix signal naming of alternate interrupt
    * Improve Interrupt clock enable
  - Generator RAL:
    * Fix issue with register arrays
    * Fix handling of multiple pages
    * Fix naming for the rimux top
  - Generator C:
    * add missing include stdint.h
    * add missing define for group address


## [0.6.0] - 2025-03-02
### Added
  - New targets:
    * JSON: a basic representation of register with field position/reset/description and kind (RW/RO/....)
    * AsciiDoctor: doc similar to HTML/latex output
    * SVD (System View Description): standard register file description used in embedded development

### Changed
  - Python and C target now uses the nb_frac property
    * Python: base field functions allows to get the floating point value
    * C: define a macro with number of fractional bits for each field (when not null)
  - Config file:
    * C casing is configurable in the configuration file
    * Support relative file location
    * Output path Can now be overridden by CLI arguments

### Bug Fixes
  - Description interpolation of $i/$f was not supporting multiple variable in a line
  - Register visibility was not respected

### Internal
  - Field structure now has a is_signed() function
  - Trait Sw :
    * All function now have an empty implementation to avoid having to implement them in each targets
    * Add option to skip the register declaration (HAS_REG_DECL)
    * Add is_last parameter to a few function (reg_footer, field_decl, reg_inst, rif_inst, rifmux_inst)
  - Trait doc: add some hook functions before register summary and register detail


## [0.5.0] - 2025-02-23
### Added
  - target py: generator for python class
  - configuration using toml file
  - New field property: `nb_frac` to specify number of fractional bits

### Changed
  - Trait Sw:
    * use RegInst/RifmuxInst in many functions instead of passing some fields
    * Add function allowing to create other file on top of the generated file (like base class in python)

### Internal
  - Update all dependencies (winnow 0.7) and switch to Rust Edition 2024
  - Field struct now has additional helper function for checking its kind (is_pulse, is_special)


## [0.4.0] - 2025-01-19
### Added
  - target ral: generator for systemVerilog Register Abstraction Layer

### Changed
  - Trait Sw:
    * Add a few const to control the generator (instance per arrays or element, hierarchical or flatten)
    * update a fw trait functions prototype to be more generic


## [0.3.3] - 2025-01-19
### Added
  - Trait SW: software trait to use as basis for generator having software access (C, python, ...)
    * C generator now based on this trait

### Changed
  - Parser:
    * Use enum for address width: ensure width is supported, and centralize some feature such as nb_byte, address mask, ...
    * check address alignment vs data width


## [0.3.2] - 2025-01-15
### Changed
  - Error message improved:
    * now contains current file name
    * explicit context name in different parser (might need more details like allowed keywords, ...)


## [0.3.1] - 2025-01-12
Crate is now a library to allow building other applications reusing parser and generators trait
