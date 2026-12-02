# RIF syntax

The syntax for the RIF is loosely inspired by YAML: a human readable text file with structure based on indentation.
It supports comments starting with `//` or `#`.

It is composed of different levels:
 - [Top](#Top) : Top level structure, only one per file, contains settings, parameters and pages
 - [Page](#Page): group of register and register instance, with a base address
 - [Registers](#Register): Register declaration, regrouping field
 - [Field](#Field) : N bits inside a register
 - [RegisterInstance](#Registerinstance): Instance name of a register with a given address

The convention notation when describing syntax is the following:
 - name inside angle bracket (e.g. `<value>`) represents a mandatory value (integer/string/expression depending on the context)
 - name inside straight bracket represents optional values or keyword  (e.g. `[<value>]` or `[kw]`)
 - List of label separated by pipe (e.g. `ro|rw|rclr`) represents a list of valid keywords expected. This can be combined with straight bracket for list of optional keywords.

The casing convention is snake_case in the RIF definition: generators have option to individually change the casing of the generated files.

## Example
Here is a simple RIF definition:
```yaml
rif: test_rif
  addrWidth: 8
  dataWidth: 16
  - Main:
    registers:
      - ctrl: "Basic control register"
        - en      = 0    0:0        "Block enable"
        - start   = 0    0:0  pulse "Start block"
        - version = 0x12 15:8 ro    "Block version"
          hw na
      - interrupt: "Interrupt register"
        interrupt rising en=0x13 mask=0x37 pending w1clr
        enable.description "Enable interrupt"
        mask.description "Mask interrupt"
        pending.description "Pending interrupt"
        - gen   = 0 7:0 rw "Generic Events"
        - busy  = 0 8:8 "Busy"
        - ready = 0 9:9 "Ready"
      - status: "Status register"
        - state  3:0 "Current state"
        - success 4:4 "Last operation succeed"
        - failed  5:5 "Last operation failed"
    instances: auto
```

---


## Top
The component regroups some top level information about the RIF, definition of signals and parameters.
Syntax is `rif: <rifName>` where rifName is the name which be used for the RTL module name as well as the base filename of all outputs.

The possible properties, indented by one level compare to the RIF declaration, are:

 - `addrWidth : <addrWidth>` : Number of bits of the address bus (byte aligned)
 - `dataWidth : <dataWidth>` : Number of bits of the data bus
 - `interface : <ifname>` : Define the type of interface used for the RIF. Possible value are default, apb, uaux.
  By default uses a memory like interface (with a done signal asserted when access is complete).
 - `description : <blabla>` : Provides some high level information.  Mainly for documentation (e.g. HTML output).
   Quotation mark are optional and removed for the first line.
   Description can be on multiple lines as long as it is indented by at least one level compare to the keyword description. For example:
```yaml
  description:
    First line of description
    Second line of description
```
 - `swClock : <clock_name0> <clock_name1>` : Name the software clocks signal _clock_name_ (clk by default). Last clock is used at Software clock while previous one can be used inside an optional bridge.
 - `hwClock : <clock_name0> <clock_name1> ...` : Declare hardware clocks. The first one will be the default one.
 - `swReset|hwReset : <rst_name> [activeLow|activeHigh] [async|sync]`: Specify reset signal for software/hardware clock. There can be as many definition of reset as tehre is of clock.
 - `swClkEn|hwClkEn : <clk_en_name> `: Specify default clock enable signal for software/hardware clocks. This can be overriden on a register basis
 - `swClear : <clear_name>` : Declare a global clear _clear_name_ active high to clear all software register (no clear by default)
 - `hwClear : <clear_name0> <clear_name1> ...` : Declare global hardware clears _clear_name_ active high to clear all hardware register (no clear by default). There should be as many signal declared as there are hwClock: same name can be repeated and the minus character `-` can be used indicate that there is no clear for the corresponding hwClock.
 - `suffixPkg : <boolean>` : Apply suffix to the generated package file as well (default: false)
 - `outputs : <output0>[, <output1> ...]` : Enable optional outputs of the RTL module. See [paragraph Outputs](#Outputs). The only output available for now is `reject`.
 - `parameters : `: Start a parameter list. See [paragraph Parameters](#Parameters).
 - `generics : `: Start a generic list. See [paragraph Generics](#Generics).
 - `- pageName : [description]` : Start a page named pageName. See [below](#Page). The name is used only inside the documentation.

The only mandatory property is at least one page.
By default the address is on 16b, the data on 32, the clock is named `clk`,
the reset is `rst_n` (asynchronous, active low) and used for both hardware and software logic.


## Outputs

The `outputs` property of a RIF adds optional outputs to the generated RTL module (nothing is added by default).
The names are case-insensitive and can be separated by commas.

### reject

`outputs: reject` adds an output structure reporting which field limit rejected a write:
 - The type is `t_<rifName>_reject`, defined in the RIF package, and the output port is named `rif_reject`.
   If this name is already used by a register output, the first free name among `rif_wr_reject`, `rif_acc_reject`, `rif_rejected`, `rif_wr_rejected` and `rif_acc_rejected` is used.
 - The structure contains one bit per field `limit` which is checked in hardware (kind `hardware` or `skip`, see the [limit](#Field) property and the [config](config.md#limit-kind)),
   named `<register>_<field>_<kind>` where kind is `error` when the rejection raises an access error on the bus and `skip` when it is silent.
   For array of registers or fields, there is one bit per element (e.g. `regs1_g_error`).
   A limit which is only checked in simulation (kind `assert` or `uvmerror`) or disabled has no bit.
 - A bit is high, combinatorially and in the same cycle as the end of the access, when a write to the register is done while the value of the field is out of its limit, unless the bypass signal of the limit is high.
   As the whole register write is dropped, several bits of the same register can be high: each bit tells which field(s) did not respect its limit.
   The output belongs to the software clock domain and is a pulse: it must be latched if it is needed later or in another clock domain.
 - The output is not generated, with a warning, if no limit is checked in hardware.
   It is not supported for a register defined as an array with a generic size, which generates an error.
 - On a RIF Mux top-level, the output of each RIF is added to the ports of the instance, using the same prefix as the other outputs of this RIF.

```yaml
rif: my_rif
  outputs: reject
```


## Parameters

A parameter is pair name/value declared with `- <NAME> = <value_or_expr>`.

Parameters can be used as reset value, field width, array size (both register and field): simply prefix the name of the parameter by `$`

Declaration of parameter can use arithmetic operation and reference other parameters: `- PARAM1 = 2*$PARAM2-1 + ceil(log2($WIDTH))`.
It supports all basic arithmetic operation and a few functions like pow, log2, log10, ceil and floor.
Note that pow, log2 and log10 output is a floating point number and should typically be associated with ceil/floor operation when the parameter value is used for field width or array size.

Parameters value can be overridden by a command-line argument `--parameters <name>=<value>`

## Generics

A generic is defined as `- <name> = [<min>:]<default>:<max> "description"`.

This generate an RTL with input parameter.
The generic value can be used for register instances array size, field width, field array size, control of optional register, optional field or optional component in a RifMux.
If no minimum value is provided, it is set to 1.


## Page
The page contains the definition of n [registers](#Register) , their [register instances](#Registerinstance) and a few page properties.

The available options, indented by one level compare to the page, are:

 - `baseAddress <offset>` : Address offset of all register inside the page. Format can be decimal (64) or hexadecimal (0x20)
 - `addrWidth <nb_bit>` : Define the page range in Number of bits. Format can be decimal (64) or hexadecimal (0x20). This is only required for external pages
 - `description` : Page description. Mainly for documentation (e.g. HTML output).
 - `clkEn : <clock_enable_name>` : Define a clock enable signal for all register in the page
 - `external` : Indicates that the page logic is external. The only logic provided will be the address decoding.
 - `optional : <condition>` : Indicate that the register of a page are instantiated only if the _condition_ is true.
  The condition should be a valid arithemtic expression where parameters can be used: this supports standard math operation (+,-,\*,\%,<<,>>) or comparison operator (==,!=,>,<,...).
 - `registers:` : Start the register declaration entry. See [below](#Register) for detail.
 - `instances:` : Start the register instances entry. See [below](#Registerinstance) for detail.
 - `include <rifName>.<pageName>` : Include a page from another RIF, both register definition and instance. This cannot be mixed with manual registers/instances entry !


## Register
The register is a group of fields with some basic properties.

Its declaration is indented by one level compare to the registers keyword and follow the syntax:
`- <reg_name>[<arraySize>|{<arraySize>}]: [(<regGroup>)] ["Register short description"]`

The optional register group is specific to the RTL view and allows to regroup multiple registers under the same structure.
regGroup can be in the form of rifname::groupname to reference a structure from another RIF.

The register can also be declared as an array, with the size (a number or a parameter) in square or curly bracket. The two kinds of array are different:
 - `<reg_name>[<arraySize>]`: the array is folded into the fields. The result in hardware is a single register where each field is an array (or a wider field if the field is not an array) with a size multiplied by the array size.
   See [Field array](#field-array).
 - `<reg_name>{<arraySize>}`: the array is an array of register instances. Each element has its own copy of all the fields, and the hardware is an array of structures.
   See [Array of register instances](#array-of-register-instances).


The register properties, indented by one level compare to the register declaration, are:

 - `clock <clock_name>` : Indicate which clock (amongst the software and all hardware clocks) should be used for this register.
    By default the first hardware clock is used for all register with write access from hardware, and the software clock used for all others.
 - `hwReset <reset_name>` : Indicate which reset (amongst all hardware reset) should be used for this register.
    By default the swReset is used for every register controled by software and the hwReset for every register controlled by hardware.
    If the clock is changed manually the reset should also be set manually
 - `clkEn <clock_enable_name>` : Define a clock enable signal for all fields in the register. If a global clock enable was defined, the value False can be used to have a register with no clock enable.
 - `description: <long description>` : More detailled register description. Mainly for documentation (e.g. HTML output).
    Description can be on multiple lines as long as it is indented by at least one level compare to the keyword description
    Description can contains latex equation enclosed between backtick: e.g. ``eq=`\\frac{e^3}{c_1 + c_2}` ``
 - `description.hidden: <extra description` : Extra description displayed only when documentation is generated without the --doc_hide flag
 - `mask|enable.description <long description>` : For interrupt register, set the description of the associated mask and enable register.
 - `external` : The register logic is handled outside of the RIF which provides additional signal related to address decoding.
 - `externalDone` : The register logic for the done access is handled outside of the RIF, allowing to add wait state.
 - `wrPulse|rdPulse|accPulse [comb|reg] [<clock_name>]` : A pulse is generated when the register is, respectively written, read or both.
    The pulse can be combinatorial (i.e. the pulse happens at the same time as the register access) or registered (i.e. one clock latency).
    By default, the read pulse is combinatorial while the write/access are registered.
    When registered, a clock can be provided to indicate a different clock than the register one to generate the pulse.
 - `interrupt high|low|rising|falling|edge [en[=<val_enable>]] [mask[=<val_mask>]] [pending] [rclr|wclr|w0clr|w1clr|hwclr] [toggle] [status=<suffix>]` : Indicates that all fields in the register are interrupts, active either on a level (high or low) or an edge (rising, falling or both).
    The optional enable property will auto declare a register to enable the interrupt with same name as the interrupt register plus \_en (configurable, see [interrupt suffixes](config.md#interrupt-registers)) with a reset value _valEnable_ (for the whole register). Every hardware interrupt goes through an and of the enable register before updating the status register.
    The optional mask property will auto declare a register to mask the interrupt with same name as the interrupt register plus \_mask (configurable) with a reset value _valMask_ (for the whole register). The interrupt request signal is the OR of an AND between the status register and the mask register. So, when the value for a field is 0, the corresponding interrupt status is asserted but this does not trigger the interrupt request.
    The optional pending property (only allowed if a mask is used) will auto declare a read-only register containing the AND of the status and the mask (which was used to generate the external interrupt request signal).
    The optional toggle property allows software to clear an interrupt even when the hardware clock is gated off (the software clock being only enabled during a register access).
    By default the status flops are clocked by the hardware clock, so a clear coming from software is only applied once the hardware clock runs again.
    With `toggle`, each status bit is instead the XOR of two flops: one toggled by the interrupt events (hardware clock) and one toggled by the software clear (software clock).
    The clear is thus effective immediately, and the read value and the interrupt request reflect it even if the hardware clock stays off.
    An interrupt event happening at the same time as a clear is never lost (event has priority, as for a standard clear).
    This costs two flops per status bit instead of one, and an XOR in the status path, but has no impact on the ports or on the register map.
    It is valid with the `rclr`, `wclr`, `w0clr` and `w1clr` clear modes (it is an error with `hwclr`), and requires that:
      - the software and hardware clocks are synchronous, i.e. different gating of the same clock source, since the two flops are not resynchronized
      - the register reset (see `hwReset`) is asynchronous: both flops must be reset together, even when the hardware clock is off
    The mechanism can also be forced on or off for a whole generation with the `interrupt_clear` [RTL option](config.md#rtl-generation-systemverilogvhdl).
    The optional `status=<suffix>` property adds a suffix to the name of the status register instantiated by `instances: auto` (e.g. `status=st` gives `<regName>_st`), and is the name to use when instantiating it manually.
    It takes precedence over the `status` [interrupt suffix](config.md#interrupt-registers) of the configuration file or command line, which applies to all interrupts without this property.
    The suffix is only used to name the register instance: it has no impact on the generated RTL signals. It should not start with an underscore, and the generated register names must remain unique.
    Default to level high, with clear on read with no mask, enable or pending if no information is provided.
 - `alt <name> [en[=<val_enable>]] [mask[=<val_mask>]]  [pending] [status=<suffix>] ["<description>"]`: only valid for interrupt register.
    Allows to define an alternative interrupt register with a different enable/mask/pending settings and a secondary interrupt request output.
    This is useful when needing two configurable interrupt lines with different priority using the same set of interrupt event
    The status register of an alternative interrupt is named `<regName>_<name>` (followed by the status suffix, if any), and its enable/mask/pending registers `<regName>_<name>_en|mask|pending`: these are the names to use for manual instances.
    The alternative interrupt inherits the `status=` suffix of the main interrupt, unless it defines its own.
 - `clear` : Synchronous clear signal for the register, setting all fields to their reset values
 - `lock [<lock_signal>]` : Signal to prevent write access to every field of the register that does not define its own field-level `lock`.
    If no _lock_signal_ is provided, it defaults to `<regName>_lock`. Not supported on a register that has a `partial` field.
 - `hidden` : Hide the register in any documentation (HTML, MIF, C Header) when the visibility is set to public (generator setting)
 - `disabled` : Force the register to its reset value. Used typically when overloading included register.
 - `reserved` : Rename register in any documentation to `rsvd` when the visibility is set to public (generator setting). Also remove description.
 - `optional : <condition>` : Indicate that the register is defined only if the _condition_ is true or different from 0.
    The condition should be a valid arithmetic expression where parameters can be used (e.g. `$REG1_EN==1`): this supports standard math operation (+,-,\*,\%,<<,>>) or comparison operator (==,!=,>,<,...).
 - `optional_acc: [na|ro|rw]`: Control the software access (ro) of register which are due to parameters value. Default is `na` (any access will generate a bus access error).
 - `- <fieldName> ...` : Define a fields named _fieldName_ inside the register. See [below](#Field) for detail.

It is also possible to include the definition from another rif file using the following syntax:

 - `- include <rifName>.*` : Include all register definition
 - `- include <rifName>.<pageName>.*` : Include all register defined in a page
 - `- include <rifName>.<regName>` : Include only one register


## Field
The field is group of bits inside a registers.

Its declaration is indented by one level compare to the register declaration and follow the syntax:
`- <field_name> [= <reset_value>]  <msb>:<lsb> [ro|rw|rclr|w1clr|w0clr|w1set|pulse|pulsecomb] ["Field short description"]`

The `reset_value` supports multiple format:
  - decimal value: if it starts by + or -, the field will be automatically flagged as `signed`
  - hexadecimal value using C or SystemVerilog notation (`0xABCD` or `11'h4CD`)
  - parameter value using `$<PARAM_NAME>`
  - enum value if the field has an enum property defined
  - floating value if the field has a number of fractional bit defined (e.g. for a field with 3 fractional bit a reset value of `4.125` will be translated as a reset value of 33).

The field position can also use the systemVerilog range syntax `<lsb>+:<width>` instead of `<msb>:<lsb>`
or even just `<width>` in which case the field is position on the next available bit (starting from 0).
The `lsb`, `msb` and `width` must be integer or a parameter (but not an arithmetic expression).
The alternative syntax is particularly useful when the width is a parameter.

Following the field position is the field software access kind: it is optional and its default value
is `ro` if no reset value is provided and `rw` if a reset value is provided.

The default hardware access kind depends on the software access:
 - If a register can be read/write by the software then the hardware access is in read-only
 - If the register is in read-only for the software then the hardware access is write-only

If both software and hardware can modify a register value, then the hardware access needs
some mechanism to indicate when its value should be used to modify the register value (via `we|wel|hwset|hwclr|hwtgl`)

The optional properties of a field, indented by one level compare to the field declaration, are:

 - `description: <long description>` : More detailed register description. Mainly for documentation (e.g. HTML output). Quotation mark are removed on the first line. Description can be on multiple lines as long as it is indented by at least one level compare to the keyword description
 - `description.hidden: <extra description` : Extra description displayed only when documentation is generated without the --doc_hide flag
 - `mask|enable|pending.description <long description>` : For interrupt register, set the description of the associated mask/enable/pending register field. Again, description can be done on multiple lines.
 - `hw [r|w|rw|na]` : Specify a type of access from the hardware
  - `r` : read-only (Default)
  - `w` : write-only
  - `rw` : read/write
  - `na` : Not accessible from HW
 - `clock <clock_name>` : Indicate which clock (amongst the software and all hardware clocks) should be used for this field. Default to use the register clock.
 - `clkEn <clock_enable_name>` : Define a clock enable signal for this field
 - `hwset [<set_signal>] [<data_signal>]` : Hardware high set the field to 1.
  The _set_signal_ can be in the form `self.field_name` in which case a field is added to the hardware structure of the register (if it does not exists).
  If _set_signal_ is in the form `reg_name.signal_name`, then it references a field in another register structure.
  If _set_signal_ is simply of the form `signal_name`, then a port with this name is added.
  If _set_signal_ starts with a dot like `.signal_name`, then it reference an internal signal of the module (for example the address decode signals).
  If no _set_signal_ is provided, a field with the name _reg_name_hwset_ is automatically added.
  When used on multi-bit field a _data_signal_ must be provided: each bit high will set the corresponding bit high in the field when the _set_signal_ goes high.
 - `hwclr [<clr_signal>] [<data_signal>]` : Hardware high set the field to 0.
  If no _clr_signal_ is provided, a field with the name _reg_name_hwclr_ is automatically added.
  When used on multi-bit field if no _data_signal_ is provided the whole field is set to 0. Otherwise only bits high in _data_signal_ are reset to 0 when _set_signal_ goes high.
 - `hwtgl [<tglSignal>] [<data_signal>]` : Hardware high toggle the field value.
  If no _tglSignal_ is provided, a field with the name _reg_name_hwtgl_ is automatically added.
  When used on multi-bit field if no _data_signal_ is provided the whole field is inverted. Otherwise only bits high in _data_signal_ are toggled _set_signal_ goes high.
 - `lock [<lock_signal>]` : Signal to prevent the field to be written. _lock_signal_ follow the same rule as _set_signal_ just above.
  If no _lock_signal_ is provided, it defaults to `<fieldName>_lock`. Overrides a register-level `lock`, if any, for this field.
  Not supported on a `partial` field.
 - `pulse [comb]` : The field stays high only one cycle after being set. If pulse is followed by `comb`, then the pulse is generated on the write signal without extra flop in the block.
 - `toggle` : When a 1 is written by software on this field, the field inverts its value.
 - `signed` : Indicates that the value stored is a signed value.
 - `we [<weSignal>]` : The copy from hardware to the RIF field value is done only when a write enable signal is high. Valid only for field with write access from hardware.
 - `wel [<welSignal>]` : Same as 'we' but write enable signal is active low.
 - `clear [<clearSignal>]` : Synchronous clear, setting the field to its reset value. _clr_signal_ follow the same rule as the hwset/hwclr/hwtgl.
  This property is slightly different from the hwclr: first the field is set to its default reset value instead of just 0
  and second the clear signal bypass the clock enable
 - `counter up|down|updown [incrVal[=<width>]] [decrVal[=<width>]] [clr] [sat]`: The field is a counter up and/or down, with optional input signal for the increment/decrement value and the clear.
  By default the increment/decrement value signals have the same width as the counter but this can be changed by specifying a number after the incr/decrVal keyword.
  Note: the counter value is not accessible by default from hardware, but this this can be changed with `hw rw` property which must be placed after the counter declaration.
 - `partial <lsb_pos>` : Indicates that this field is larger than the register and that the LSB correspond to the bit _lsb_pos_ of a larger field. The field name must be identical in each register definition.
 - `interrupt high|low|rising|falling|edge [en=<val_enable>] [mask=<val_mask>] [rclr|wclr|w0clr|w1clr|hwclr] [toggle|notoggle]` : override default interrupt settings.
  `toggle` and `notoggle` respectively enable or disable the [toggle clear](#register) mechanism for this field, whatever the register setting.
 - `limit ([<min>:<max>]|{<v0>,<v1>,<...>}|enum|external) [bypass=<signal>] [kind=<kind>]` : Limit valid write value for a field.
    The limit can be a range in the form of `[min:max]` (min & max included, one can be omitted), a set of value with `{v0,v1,v2}`, an external logic (keyword `external`)
    or, when the field is an enum using the keyword `enum` will automatically limit the value to the enumerated values.
    When writing an invalid value, the register will not be updated and an access error will be raised on the control bus.
    If a bypass signal is provided with `bypass=<signal>`, when the signal is high the limit is ignored.
    The optional `kind` overrides for this field how the limit is implemented in RTL, instead of using the generator settings (`limit` and `force_limit`, see [config](config.md)).
    It is case-insensitive and can be one of:
      - `hardware` (or `hw`): invalid write is dropped and an access error is raised on the bus (default).
      - `skip`: invalid write is dropped silently, no access error is generated.
        Since the check is done on the whole register write, the other fields of the register are not updated either.
      - `assert` (or `sim`): limit is only checked in simulation with an assertion, the register is updated.
      - `uvmerror` (or `uvm`): limit is only checked in simulation with a `uvm_report_error`, the register is updated.
      - `disabled` (or `none`): limit is not checked.
 - `nb_frac [value]` : Number of fractional bits for fixed-point representation. This can be used in description with `$f` to display the format of the field:
    for example `s7.4` or `u8.10` for respectively a signed 7 bits wide field  with 4 fractional bits (range [-4:3.9375] with a precision of 1/16)
    or an unsigned 8 bits wide field with 12 fractional bits (range [0:0.249] with a precision of 1/1024).
 - `password [once=<val>] [hold=<val>] [protect]` : The field is used to generate an internal signal named `<regname>_<fieldname>_locked` which is initialized to 1
  and reset to 0 if the written value match one of the password value. If the password corresponds to the once value the field will stay low until the next write.
  If it corresponds to the hold value, it stays low until a value different from the a valid password is written.
  The optional `protect` will lock the password until the next reset if a wrong value (except 0) is written.
  This field has automatically the property `hidden` (i.e. won't appear in public documentation).
  The read value correspond to the state of the password: 1 for locked, 0 for unlocked once, 2 for unlocked hold and 3 for stuck (i.e. need reset).
 - `hidden` : allows to hide the field in any documentation (HTML, MIF, C Header) when the visibility is set to public (generator setting)
 - `disable` : force the field to the reset value. Used typically when overloading included register.
 - `reserved` : Renamed field in any documentation to `rsvdxx` (where xx is the LSB) when the visibility is set to public (generator setting). Also remove description.
 - `optional : <condition>` : Indicate that the field is defined only if the _condition_ is true.
  The condition should be a valid arithmetic expression where parameters can be used. For example: `$WIDTH<16 * $FIELD_EN`
  The condition can also be the name of a generic (e.g. `$FIELD_EN`), in which case it must be used alone: the field is enabled when the generic is not 0.
  A disabled field is forced to its reset value: software writes are ignored and hardware is ignored (the hardware value is not used, and read value is the reset value).
  With a generic, the field stays in the register structure, but the logic is removed by the synthesis when the generic is 0.
  This is not supported for password, counter or partial field.

The value described as signals (_set_signal_, _clr_signal_, _tglSignal_) can not only be signal name but also simple logical expression, using systemVerilog syntax.
For example `hwset (self.field_en && !reg1.freeze)`.

Some fields can be declared as `enum`, with description of each possible value.
This starts by adding the property enum with `enum : [type|<type_name>|<pkg::name>]`:
 - If no type is provided the enum values are only part of the documentation.
 - If the keyword type is provided a typedef enum will be declared with the type name `e_regname_fieldname`.
 - If a simple type name is used, this override the default value of type.
 - If the type name is preceded by a scope package (`my_pkg::my_type`), then the type is assumed to be defined in another package.
The enum property must then be followed by a list of all possible value, indented one level compare to the enum property, following the syntax `- <name> = <value> [(<reprValue>)] "description"`.
The optional _reprValue_ can be an integer or a float: it allows to provide the real value behind an enum for example when the enum is a list of data-rate
For example:
```yaml
  - decoder: "Viterbi decoder control register"
    - coding_rate = 0    4:2   rw "Coding rate selection"
      enum: e_cr
        - CR_1_2    = 0 "Code rate 1/2"
        - CR_2_3    = 1 "Code rate 2/3"
        - CR_3_4    = 2 "Code rate 3/4"
```

A field can also be declared as array by simply giving the array size with the fieldname: `- <fieldName>[<arraySize>] ...`:
  - The reset value can be given either as a single value when all element have the same value or as an array of value enclosed in curly bracket (e.g. `- arr[5] = {1,2,3,4,5}`).
  - The position of the field corresponds to the position of the field at index 0.
  - The others are auto-instantiated, with a position that increment by the size of the fields by default. To change the increment, add the property `arrayPosIncr <value>`.
  - It is also possible to have an array that extends on more than one register: this works like the partial field, with the property `arrayPartial <offset>`.
    The registers must belong to the same register group.
    Another possibility is to declared the register itself as an array with square bracket (`<reg_name>[<arraySize>]`): the total field array size will be given by
    the register array size multiply by the field array size or the length of the reset value array if it is bigger than the field array itself.
    A field which is not an array becomes a wider field, with one slice for each register: this is equivalent to multiple registers with a partial field.
    Its reset value is the whole value of the wider field (a list of reset values is not allowed on a field which is not an array).
    To have one structure per register instead, use an [array of register instances](#array-of-register-instances).
  - In the description, the field index can be referenced by `$i` or even in a formula such as `${2*i+1}`.

First example of field array split on two distinct register. This create a field array `coeff` with a total size of 5 elements of 7 bits.
The first three elements are inside `reg1` starting at bits 8, 16 and 24 due to the use `arrayPosIncr` while the last two element are inside `reg2` at position 0 and 8.
The description of each `coeff` register will be "Coefficient value 0", "Coefficient value 1", ...
```yaml
  - reg1 : (ctrl) "Control register 1"
    - enable = 0 0:0 "Enable block"
    - status   0 7:4 ro "Block status"
    - coeff[3] = {0x01,0x12,0x23} 14:8 "Coefficient value $i"
      arrayPosIncr 8
  - reg2 : (ctrl) "Control register 2"
    - coeff[2] = {0x34,0x45} 6:0  "Coefficient value $i"
      arrayPosIncr 8
      arrayPartial 3
```

This second example shows the use of a register array definition. The total size of fields key and val is 5.
```yaml
  - reg_kv[5] : (ctrl) "Key value pairs $i"
    - key[1] = {0,1,2,3,4} 7:0 "Key $i"
    - val[1] = {0x101,0x202,0x303,0x404,0x505} 27:8 "Value $i"
```

### Array of register instances
When the register is declared with curly bracket `- <reg_name>{<arraySize>} ...`, it defines `arraySize` instances of the register, at consecutive addresses.
In hardware this is an array of structures, the same as a register instantiated as an array (`- <reg_name>[<arraySize>]` in the instances).
The difference is that the size is part of the register definition, so it also works with `instances: auto`.
 - The reset value of a field can be a single value used by all instances, or a list of values `{v0,v1,...}` with exactly one value per instance.
   A reset value can still be overridden for one instance in the register instances (e.g. `[1].field.reset = 3`).
 - A field can be an array: each instance then contains the whole field array.
   Its reset value can be a single value, a list with one value per element (used by all instances), or a list with one value per element for each instance (instance 0 first).
 - `$i` in the description of the register is replaced by the index of the instance, as well as in the description of its fields which are not an array.
   In the description of a field array, `$i` is the index of the field element.
 - All registers belonging to the same register group must be declared with the same array size.
 - The register can not have a `partial` field, a field array split over multiple registers (`arrayPartial`), nor be an interrupt.
 - The array can not be defined again in the register instance.

This example creates 4 registers `chan` at address 0, 4, 8 and 12, each with a field `gain` with a different reset value:
```yaml
  - chan{4} : "Channel $i control"
    - en   = 0            0:0 "Enable of channel $i"
    - gain = {1,2,4,8}    7:4 "Gain of channel $i"
```

Example with a field array: the 4 registers each contain two `tap` elements, with the reset value of each element given for each register.
```yaml
  - filt{4} : "Filter $i"
    - tap[2] = {1,2, 3,4, 5,6, 7,8}  15:8 "Tap $i"
```


## RegisterInstance
If all the register declared have to be instantiated just once, in order, the simplest way is to simply use `instances: auto` or `instances: auto-legacy`.

The `auto-legacy` mode uses legacy order for interrupts (mask before enable), while `auto` uses the standard order (enable before mask).

If the auto keyword is not used, then all instance of register are added with the following syntax,
indented by one level compare to the instances keyword:
`- <reg_name> [= <regType>] [(<groupName>)] [@ <regAddr>]`

By default the register type is the same as the register name, and the address is auto incremented compare to the previous register.

The address is always aligned on byte, no matter what the address width.

The _groupName_ is only necessary when there is multiple instances of register belonging to a register group.

It is possible to override some properties at the instance level. Here the syntax to use, indented by one level
 - `description : <bla bla>` : register description, can be multi-line as long as it is indented by another level. Quotation mark on first line are removed.
 - `hw r|w|rw|na` : change the hardware access of a register
 - `<field_name>.description <bla bla>` : change a field description
 - `<field_name>.reset = <rst_val>` : change a field reset value. For a field array, the value is used by all elements, or a list `{v0,v1,...}` gives the value of each element (see [array override](#array-override)).
 - `<field_name>.disable [= <disable_val>]` : disable a field (i.e. value is fixed). If no value is provided, it default to the reset value.
 - `<field_name>.optional : <condition>` : Same as the field `optional` property: the field is disabled if the _condition_ is false. The condition can be a parameter expression or a generic.
 - `optional : <condition>` : Indicate that the register is created only if the _condition_ is true or different from 0.
 - `optional_acc: [na|ro|rw]`: Control the software access (ro) of register which are due to parameters value. Default is `na` (any access will generate a bus access error).

It is also possible to create an array of register by specifying `- <regname>[<arraysize>]`.
The address is auto-incremented for each register instance. `$i` in the description of the register and of its fields is replaced by the index of the register.
Note that if the register is part of a group, all the register must be instantiated with the same array size.

It is possible to override properties of array element (register or fields). The array index can be a single value (`[0]`), a comma separated list (`[1,5]`) and/or a range (`[0:3]`).

Here is an example with a register array and various override:
```yaml
    instances:
      - version   @ 0x00
      - cfg[$NUM_PINS] = cfg
        description:  GPIO[$i]  configuration register
        [0,5,6].pull_mode.reset = 2
        [0:6,12:14].clk_en.disable = 0
```

### Array override
The reset value of a field can be overridden with a list `{v0,v1,...}`, following the same rules as in the field definition. The name of a field array (without index) applies to all its elements.
 - Field array: `<field>.reset = {v0,v1,...}` gives one value per element. A single value is used by all elements.
 - Scalar field in an [array of register instances](#array-of-register-instances) (or in an array of registers declared in the instance): `<field>.reset = {v0,v1,...}` gives one value per register.
 - Field array in an array of register instances: the list has either one value per element (same for all registers), or one value per element for each register (register 0 first).
 - With a register index (e.g. `[1].<field>.reset = {v0,v1}`) only the field of this register is changed: the list then has one value per element of the field array.
 - A list is rejected when used on explicit elements of a field array (e.g. `<field>[1].reset = {1,2}`): use a single value.
 - The size of the list must match one of the cases above.

```yaml
    registers:
      - taps : "Filter taps"
        - coef[4] = 0 7:0 "Coefficient $i"
      - chan{4} : "Channel $i"
        - gain = 0 3:0 "Gain"
        - tap[2] = 0 15:8 "Tap $i"
    instances:
      - taps
        coef.reset = {1,2,4,8}
      - chan
        gain.reset = {1,2,4,8}
        tap.reset = {1,2,3,4,5,6,7,8}
```

## Extra information
In almost every context (rif, rifmux, register/field definition and instance) it is possible to attach
some extra information stored in a dictionary to be used by a custom generator.
This starts with `info:` and then each line indented by one level below this should have the format `- <key> : <value>`
where _key_ is a single word and _value_ is a quoted or unquoted string. Value can be omitted, in which case it is set to True


# RIF Mux syntax

The RIF Mux allows to instantiate multiple RIF with a given address offset for each.

It always starts with `rifmux: <name>`

The possible properties, indented by one level compare to the rifmux declaration, are:

 - `dataWidth <data_width>` : Number of bits of the data bus
 - `addrWidth <addr_width>` : Number of bits of the address bus (byte aligned). Should be large enough to address all instantiated register (i.e. ceil(log2(nb_reg * data_width/4)))
 - `interface : <ifname>` : Define the type of interface used to control the RIF Mux. Possible value are default, apb, uaux.
  By default uses a memory like interface (with a done signal asserted when access is complete).
 - `parameters : `: Start a parameter list. See [paragraph Parameters](#Parameters).
 - `generics : `: Start a generic list. See [paragraph Generics](#Generics).
 - `top` : Specify the top-level RIF component name
 - `enable : [true|false]` : Add an enable input to the access of all RIF instances (see [Access enable](#access-enable)). Value defaults to true when omitted.
 - `map:` : start the mapping of RIFs in the memory space


Each entry of the map is indented by one level compare to the map keyword and follow the syntax:
`- <rif_name> = <rif_type> @ <rifAddr> ["short description"]`

Every RIF definition should be either in the same directory as the rifmux or in the include path list define on the command line.

RIF instance properties are:
 - `optional : <condition>` : Indicate that the component is instantiated only if the _condition_ is true.
  The condition should be a valid arithemtic expression where parameters can be used: this supports standard math operation (+,-,\*,\%,<<,>>) or comparison operator (==,!=,>,<,...).
  The condition can also simply the name of a generic.
  If the condition is set to enable, this add ports on the RIFmux with a structure of enable for each RIF instance. When the corresponding enable signal is low,
  the rif_en signal of the corresponding RIF instance is forced to 0.
 - `enable : [true|false]` : Control the access to the instance with an external enable signal (see [Access enable](#access-enable)). A group can also have an `enable : [true|false]` property, indented at the same level as the instances of the group, which applies to all the instances of the group.

For each RIF instance it is possible to override :
 - the description using `description : ...`.
 - parameters value with a `parameters:` section using the same syntax as the RIF (cf. [Parameters](#Parameters)).
 - suffix name using `suffix : <suffix_info>` to add a suffix to the file generated (useful when using parameters different from default).
   The suffix info is a name, optionally followed by a list of flags in parenthesis: `<name>[(alt,pkg,doc,doc_type)]`:
   * `alt`: place the suffix before `_rif` (e.g. `name_suffix_rif`) instead of at the end of the name
   * `pkg`: also apply the suffix to the RTL package
   * `doc`: also apply the suffix to the type name used in the documentation (the documentation file name is suffixed by default)
   * `doc_type`: apply the suffix to the type name used in the documentation only
   See [Suffixes](config.md#suffixes) for how the artifacts receiving the suffix can be selected globally.

You can also use external RIF (to access memory-like block) with the syntax:
`- <rif_name> external <addr_width> @ <rifAddr>` where _addr_width_ is the range of address that can be addressed in number of bits.

The address can be made relative:
 - Using `@+` instead of `@` uses the rifAddr as an offset to the previous absolute address
 - Using `@+=` is the same, except it also update the previous absolute address

### Access enable

The access to a RIF instance can be protected by an external signal, for example to block accesses when an untrusted condition happens.
The `enable` property can be set, from lowest to highest priority:
 - on the rifmux: applies to all RIF instances
 - on a group: applies to all RIF instances of the group, overriding the rifmux setting
 - on a RIF instance: overriding the group and rifmux setting (`enable : false` removes the enable inherited from a group or the rifmux)

The rifmux package then contains a structure `t_<rifmux>_en` with a 1b member, named after the instance, for each instance with an enable.
The RIFmux has an extra input `rifmux_en` of this type: the `en` signal of the RIF instance interface is and-ed with the corresponding `rifmux_en.<instance_name>`.
When the enable is low the RIF is not selected, so the access is handled as an access to an invalid address.


### Example
```yaml
rifmux: soc_rifmux
  addrWidth:  20
  dataWidth:  32
  parameters :
    - AON_ADDR_BASE = 0xC0000
    - MDM_ADDR_BASE = 0xD0000
  interface : default
  map:
    group: AON @ $AON_ADDR_BASE  "Always-On Power domain"
      - pmu_aon    = pmu_aon      @ 0x0000
      - ccu_aon    = ccu_aon      @ 0x1000
        parameters:
          - HAS_LF_XOSC = True
    group: MDM @ $MDM_ADDR_BASE  "Modem Power domain"
      - mdm0          = modem       @ 0x0000
        description : Modem 0 with high speed support
        parameters:
          - tx.HIGH_SPEED = True
          - rx.HIGH_SPEED = True
      - mdm1          = modem       @+= 0x200
        description : Modem 1
        suffix: ctrl=dmi(alt)
      - mdm2          = modem       @+= 0x200
        description : Modem 2 (low power)
        parameters:
          - rx.LOW_POWER = True
    // Analog control, not part of any group
    - ana_fe = ana_fe @ 0xF0000
```