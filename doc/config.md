# Configuration File Documentation

The RIF generator uses a TOML configuration file to control various aspects of documentation/code generation.

## Basic Configuration

### Top-Level Options

```toml
# Required: Path to the RIF file to compile
filename = "my_chip.rif"

# Optional: Reference path for relative paths (auto-detected from config file location)
path = "/path/to/project"

# Optional: List of include paths for referenced RIF files
include = ["./include", "../common"]

# Optional: List of included references to generate (use ["*"] for all)
gen_inc = ["*"]

# Optional: List of included references to generate locally,
# i.e. using the RIF file location as the reference for relative path
# (use ["*"] to match all components in gen_inc)
local = ["module1", "module2"]

# Required: List of target formats to generate
targets = ["sv", "c", "html", "py", "ral"]

# Optional: Generate only public registers/fields (hide private ones)
public = false

# Optional: Override the HDL interface type
# Valid values: "default", "apb", "uaux"
interface = "apb"

# Optional: Select the artifacts on which suffixes are applied (see Suffixes section)
# Default: RTL module and the name of all generated files
suffix_targets = ["rtl", "doc"]

# Deprecated: use suffixes only for the RTL module, same as suffix_targets = ["rtl_type"]
suffix_rtl_only = false

# Optional documentation base address offset
doc_base_offset = 0xF0_0000
```

### Parameters/Generics

Override parameter or generic values defined in RIF files:

```toml
[parameters]
DATA_WIDTH = 16
dma1.ADDR_WIDTH = 12
```

The generics only applies to documentation generator
```toml
[doc_generics]
gpio.NB_IO = 32
digtop.dma.NUM_CHANNELS = 4
```

### Output Paths

Specify where generated files should be placed.

There are a few fallback target:
 - `doc` correspond to any document generator (htnl, latex, adoc, mif, json)
 - `sw` correspond to any software generator (c, python, svd, ipxact)
 - `rtl` correspond to any hardware generator (sv, vhdl)
 - `sim` correspond to any simulation generator (ral)

```toml
[outputs]
# Documentation outputs
doc = "./doc"
html = "./doc/html"
latex = "./doc/latex"
adoc = "./doc/adoc"
mif = "./doc/mif"
json = "./doc/json"

# Software outputs
c = "./sw/include"
sw = "./sw"
py = "./python"
svd = "./sw/svd"
ipxact = "./sw/ipxact"

# Hardware outputs
rtl = "./rtl"
sv = "./rtl/sv"
vhdl = "./rtl/vhdl"

# Simulation outputs
sim = "./sim"
ral = "./sim/ral"

# Custom target outputs
custom_target = "./custom"
```

### Suffixes

When generating RIF using parameters, it is sometimes useful to add suffix to the generated file.

The syntax to set the suffix of a rif is to defined a new table named `[suffixes.<rif_name>]` and provides at least a name.
There are optional key/value boolean pairs, default to false:
 - `pkg` : Suffix apply to the generated RTL package (name and file) as well
 - `doc` : Suffix apply to the documentation type name as well (the file name of the documentation is already suffixed by default)
 - `doc_type` : Suffix apply to the documentation type name only
 - `alt_pos` : Place suffix before the \_rif instead of after the name, for example `spi_full_rif` instead of `spi_rif_full`

```toml
[suffixes.spi]
name = "full"
pkg = true
alt_pos = true

[suffixes.uart]
name = "lite"
doc_type = true
```

The same flags can be set on the command line, with `--suffix name(alt,pkg,doc,doc_type)`, or on a RIF instance in a rifmux (see [syntax](syntax.md)).

#### Suffix targets

The suffix can be applied to different artifacts, which are selected with the `suffix_targets` list (`--suffix_targets` on the command-line, comma separated):

| Target     | Artifact on which the suffix is applied                                                      |
|------------|----------------------------------------------------------------------------------------------|
| `rtl_type` | RTL module name and its file (the file name always follows the module name)                  |
| `rtl_pkg`  | RTL package name and its file                                                                |
| `rtl`      | Shortcut for `rtl_type` and `rtl_pkg`                                                        |
| `doc_file` | File name of the documentation (html, adoc, latex, mif, json)                                |
| `doc_type` | RIF type name used inside the documentation (titles, tables, links)                          |
| `doc`      | Shortcut for `doc_file` and `doc_type`                                                       |
| `sw`       | File name of software outputs (C header, python, svd, ipxact)                                |
| `sim`      | File name of simulation output (RAL)                                                         |

When `suffix_targets` is not set, the default is `["rtl_type", "doc_file", "sw", "sim"]`:
the suffix is applied to the RTL module and to all generated files, but not to the RTL package nor to the type name inside the documentation.
The flags of a suffix (`pkg`, `doc`, `doc_type`) enable additional targets for this suffix only,
so they can be used to override the default for a specific RIF.

```toml
# Suffix on RTL module/package and on documentation file/type name, but not on software and simulation files
suffix_targets = ["rtl", "doc"]

# Suffix only on the type name of the documentation: all generated file names are unchanged
suffix_targets = ["doc_type"]
```

The option `suffix_rtl_only` is deprecated: it is equivalent to `suffix_targets = ["rtl_type"]`.
When both options are set, `suffix_targets` is used.

### Interrupt registers

A register with the `interrupt` property automatically generates up to four registers: the status register
and the optional enable, mask and pending registers. Each register name is the name of the interrupt register
followed by an underscore and a configurable suffix.

```toml
[interrupt]
status  = ""        # Default: no suffix, the status register keeps the name of the register definition
enable  = "en"      # Default: en
mask    = "mask"    # Default: mask
pending = "pending" # Default: pending
```

All keys are optional. The suffixes are given without the leading underscore, which is added automatically when the suffix is not empty.
The same options are available on the command-line with `--interrupt_status`, `--interrupt_enable`, `--interrupt_mask` and `--interrupt_pending`
(e.g. `--interrupt_status status --interrupt_enable ie`), and override the configuration file.

With `status = "status"`, `enable = "ie"` and `mask = "msk"`, an interrupt register `intr` is instantiated as `intr_status`, `intr_ie`, `intr_msk` and `intr_pending`.

The status suffix can also be set per interrupt in the RIF with the `status=<suffix>` property (see [register properties](syntax.md)), which then takes precedence over this setting.

Rules:
 - the `enable`, `mask` and `pending` suffixes cannot be empty, and the four suffixes must be different
 - suffixes can only contain letters, digits and underscores, and cannot start with an underscore
 - the suffixes apply to the name of the register instances in all targets, to the type name of the enable/mask/pending registers
   and to the RTL signals of these registers. The status suffix only changes the register instance name:
   the RTL signals, the hardware port and the register type of the status register keep the name of the register definition.
 - with manual instances (no `instances: auto`), the registers are referenced by their suffixed name, e.g. `- intr_ie` instead of `- intr_en`

### Casing

It is possible to specify the casing use in regiater/field name either globaly or for each generator (if supported by the generator).

The casing options supported are :
 - `Raw`: as-is, casing is not modified
 - `Snake` : snake_case
 - `Pascal`: PascalCase
 - `Camel`: camelCase
 - `Kebab`: kebab-case
 - `Title`: Title Case

# Optional: Specify casing convention for generated code
# Valid values depend on target language
casing = "Snake"

### Reserved keywords handling

The parser can check that field name are not using keyword of certain language.
For the moment it support only a check on common keyword from SystemVerilog and VHDL which could be used as field name.

If a field has the same name as a keyword, the parser will generate an error if the setting `error` is true (default)
of a warning and will prefix the name with an underscore to avoid a syntax error in the generated file.

```toml
# Optional: Specify reserved keyword handling
# This example correspond to the default value
[keywords]
sv = true
vhdl = false
error = true
```

## Target-Specific Configuration

Each generator can have its own options, and can override also default setting such as `gen_inc` or `local`.

### HTML Generation

```toml
[html]
# Optional: Path to custom CSS file
css = "./custom.css"

# Optional: Split output into multiple files (one file per RIF)
split = true

# Optional: casing of register/field
casing = "Snake"

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"
```

### AsciiDoctor Generation

```toml
[adoc]
# Optional: Split output into multiple files (one file per RIF)
split = true

# Optional: Override global gen_inc for this target
gen_inc = ["module1", "module2"]

# Optional: Override global local for this target
local = ["*"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"

# Optional: casing of register/field
casing = "Snake"

# Optional: table kinds where [%unbreakable] is added to prevent page breaks
# Valid values: rifmux, rif_inst, page, reg_inst, layout, field, field_rsvd
# Use ["*"] to apply to all table kinds
unbreakable = ["field", "reg_inst"]
```

### C Header Generation

```toml
[c]
# Optional: Name of base address offset constant (default: PERIPH_BASE_ADDR)
base_offset = "CUSTOM_BASE_ADDR"

# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"
```

### RTL Generation (SystemVerilog/VHDL)

```toml
[rtl]
# Optional: Number of pipeline levels for register access (default: 1)
# Currently ignored
nb_pipe = 2

# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1", "module2"]

# Optional: list of path for custom bridge implementation (relative path to this config file)
bridge_path = ["../hdl"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"

# Generate constant for register address in the package
const_reg = true

# Generate constant for field reset/position/width
const_field = true

# Add one pipe level to generate the invalid address in a Rifmux when no RIF is selected
rifmux_pipe_invalid = true

# Configure how limits are generated (case-insensitive, see below): Hardware, Skip, Assert or UvmError
limit = "Hardware"
# Force limit on all enum fields which have no `kind` set in their limit (same options as above, default: no forced limit)
force_limit = "UvmError"

# Optional: how software-cleared interrupts are implemented (default: "rif")
#  - "rif"    : follow the `toggle` property of each interrupt in the RIF
#  - "toggle" : force the toggle scheme on every interrupt with a software clear (rclr, wclr, w0clr, w1clr)
#  - "direct" : force the direct scheme, ignoring any `toggle` in the RIF
interrupt_clear = "rif"
```

#### Limit kind

The `limit` option selects how the `limit` property of the fields (see [syntax](syntax.md#field)) is implemented in RTL,
and `force_limit` how the limit on the value of all enum fields is implemented (restricting the value to the enumerated ones when the field has no `limit` property).
The values are case-insensitive and have some aliases:

| Value                    | Behavior                                                                                                  |
|--------------------------|-----------------------------------------------------------------------------------------------------------|
| `Hardware` (`hw`)        | Checked in hardware: an invalid write is dropped and an access error is raised on the bus (default for `limit`) |
| `Skip`                   | Checked in hardware: an invalid write is dropped silently, with no access error                           |
| `Assert` (`sim`)         | Checked in simulation only with an assertion: the register is updated                                     |
| `UvmError` (`uvm`)       | Checked in simulation only with `uvm_report_error`: the register is updated                               |
| `Disabled` (`none`, `off`) | Not checked (default for `force_limit`)                                                                 |

The same values are accepted on the command line with `--rtl_limit` and `--rtl_force_limit`.

A field can override these settings with the `kind` option of its limit, e.g. `limit [0:7] kind=skip`.
The resolution is then:
 - field with a limit and a `kind`: the field `kind`
 - enum field (software-writable) without `kind`: the `force_limit` option, even if the field has its own `limit`
 - other field with a limit and no `kind`: the `limit` option

With `Hardware` and `Skip` the write of the whole register is dropped as soon as one of its fields is invalid.
When both kinds are mixed in a register, the access error is generated only if an invalid field uses `Hardware`.
As no error is returned to the bus master, a testbench (like an UVM register model) will consider the write as done: the expected value of a skipped field must be handled by the user.

#### Interrupt clear scheme

By default the status of an interrupt register is cleared directly by the hardware-clocked flops, so a software clear is only
effective when the hardware clock is running. The `toggle` property of the `interrupt` register
(see [syntax](syntax.md#register)) removes this restriction: the clear is stored in a flop clocked by the software clock,
and the status is the XOR of this flop with a hardware-clocked event flop. The generated ports and the register map are identical in both schemes.

The `interrupt_clear` option selects which scheme is used at generation time, regardless of the RIF content:

| Value      | Behavior                                                                                         |
|------------|--------------------------------------------------------------------------------------------------|
| `"rif"`    | Default. Use the toggle scheme only for interrupts declared with `toggle` (and not `notoggle`)    |
| `"toggle"` | Use the toggle scheme for all interrupts with a software clear, including `notoggle` fields      |
| `"direct"` | Use the direct scheme for all interrupts, including those declared with `toggle`                 |

The same option is available on the command-line with `--rtl_interrupt_clear <rif|toggle|direct>`, and overrides the configuration file.

Rules:
 - the toggle scheme requires synchronous software and hardware clocks and an asynchronous register reset (see [syntax](syntax.md#register))
 - `hwclr` interrupts never use the toggle scheme: with `"toggle"` they are left unchanged (with a warning), while `toggle` written explicitly in the RIF on an `hwclr` interrupt is an error
 - forcing `"toggle"` on an interrupt whose reset is not asynchronous is an error

### Register Abstraction Layer (RAL)

```toml
[ral]
# Optional: Name of register block class (default: uvm_reg_block)
class = "my_reg_block"

# Optional: Macro name for RAL instantiation (default: ral_create_reg_block)
macro_name = "MY_RAL_MACRO"

# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1=sim", "module2=../sim"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"

# Optional: List of package import per register block
imports.blk0 = "blk0_sim_pkg"
imports.blk1 = "blk1_sim_pkg"

# Optional: force the ise of the base class rather than extending from another RIF
# Usefull when the base RIF should stay confidential
force_base = true
```

### Python Generation

```toml
[py]
# Optional: Target Python version
# Valid values: "3.8", "3.9", "3.10", "3.11", "3.12"
version = "3.10"

# Optional: Python class naming convention
class = "MyPeripheral"

# Optional: path where regmap.py should be created
# If a class is define, the class name is used as filename
regmap_dir = ../my_lib

# Optional: Create an __init__.py file in the output path
init_file = false

# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"
```

### JSON Generation

```toml
[json]
# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"
```

### SVD (System View Description)

```toml
[svd]
# Optional: Vendor name for SVD file
vendor = "MyCompany"

# Optional: Version string for SVD file
version = "1.0.0"
```

### IP-XACT Generation

```toml
[ipxact]
# Optional: Vendor identifier
vendor = "mycompany.com"

# Optional: Library name
library = "peripherals"

# Optional: Version string
version = "2.1.0"

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"
```

### LaTeX Generation

```toml
[latex]
# Optional: Split output into multiple files (one file per RIF)
split = true

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"

# Optional: casing of register/field
casing = "Snake"
```

### MIF (Framemaker) Generation

```toml
[mif]
# Optional: Split output into multiple files (one file per RIF)
split = true

# Style definitions for different elements
anchor = "Anchor"
h2 = "Heading2"
h3 = "Heading3"
table_title = "TableTitle"
table_heading = "TableHeading"
table_cell = "TableCell"

# Table styles by type
table_kind_rifmux = "RifMuxTable"
table_kind_mapping = "MappingTable"
table_kind_reg = "RegisterTable"

# Column width specifications
width_3col = [2.0, 3.0, 4.0]    # For 3-column tables (RifMux, Pages)
width_4col = [1.5, 2.0, 1.0, 3.0]  # For 4-column tables (registers)
width_5col = [1.0, 1.5, 1.0, 1.0, 3.0]  # For 5-column tables (fields)

# Optional: Override global gen_inc for this target
gen_inc = ["*"]

# Optional: Override global local for this target
local = ["module1"]

# Optional: Sub-directory name for generated file which are not the top level
subdir = "subdir_name"

# Optional: casing of register/field
casing = "Snake"
```

## Complete Example

```toml
# Basic configuration
filename = "my_soc.rif"
include = ["./common", "../ip_library"]
gen_inc = ["*"]
local = ["spi", "uart"]
targets = ["sv", "c", "html", "py", "ral", "svd"]
public = false
suffix_targets = ["rtl_type", "doc_file"]

# Parameters
[parameters]
DATA_WIDTH = 32
NUM_INTERRUPTS = 16
BASE_ADDR = 0x40000000

# Output paths
[outputs]
rtl = "./generated/rtl"
c = "./generated/sw/include"
html = "./docs/html"
py = "./python/drivers"
sim = "./verification/ral"
svd = "./sw/svd"

# Suffixes
[suffixes.spi]
name = "full"
pkg = true
alt_pos = true

# Target-specific settings
[html]
css = "./docs/custom.css"
split = true

# Interrupt register suffixes
[interrupt]
status = "status"
mask = "msk"

[c]
base_offset = "SOC_BASE_ADDR"

[py]
version = "3.10"
class = "SocPeripheral"

[ral]
class = "soc_reg_block"
macro_name = "SOC_RAL_CREATE"

[svd]
vendor = "MyCompany"
version = "1.2.0"

[rtl]
nb_pipe = 1
```
