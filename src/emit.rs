//! Render one checked unit at a time. Presentation and build paths share emitters.
mod numeric;
use crate::check::{Event, Inst::*, Region, Slot, Unit};
use crate::syntax::{Math, Op, Type};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write;

pub fn ir(unit: &Unit) -> Value {
    Value::Array(
        unit.code
            .iter()
            .map(|inst| match inst {
                Number(d, bits) => json!(["number", d, format!("{:?}", unit.numbers[d]), bits]),
                Text(d, s) => json!(["str", d, s]),
                TextLen(d, s) => json!(["byte_len", d, s]),
                StorageWords(d, k, c, old) => json!(["storage_words", d, k, c, old]),
                RegionStorage(d, k, c, b, old, _) => json!(["region_storage", d, k, c, b, old]),
                HandleValid(d, s) => json!(["valid_owner", d, s]),
                TextValid(d, s) => json!(["valid_slice", d, s]),
                Aggregate(d, fields) => json!(["aggregate", d, fields]),
                Project(d, v, i, _) => json!(["field", d, v, i]),
                Update(d, i, v) => json!(["set_field", d, i, v]),
                Arena {
                    id,
                    base,
                    cursor,
                    policy,
                    borrowed,
                } => json!(["arena", id, base, cursor, policy, borrowed]),
                Reset(id, cursor) => json!(["reset", id, cursor]),
                Retire(d) => json!(["retire", d]),
                Bump {
                    dst,
                    base,
                    cursor,
                    start,
                    count,
                } => json!(["arena_allocate", dst, base, cursor, start, count]),
                Life(event) => match *event {
                    Event::Open(id) => {
                        let p = &unit.places[id];
                        let kind = if p.owner {
                            "owner"
                        } else if p.parent.is_some() {
                            "borrow"
                        } else {
                            "storage"
                        };
                        json!([kind, id, p.root, p.parent, p.exclusive, p.at.line])
                    }
                    Event::Read(id) => json!(["read", id]),
                    Event::Write(id) => json!(["write", id]),
                    Event::Move(id) => json!(["move", id]),
                    Event::Lock(id) => json!(["defer_move", id]),
                    Event::Finish(id) => json!(["consume_deferred", id]),
                },
                Describe(d, r) => json!(["describe", d, r.base, r.offset, r.len]),
                Allocator(d, limit) => json!(["allocator", d, limit]),
                Allocate(d, a, n) => json!(["buffer_zeroed", d, a, n, d + 3]),
                Release(d) => json!(["release", d]),
                Forget(r) => json!(["invalidate", r.base]),
                Pack(d, tag, v) => json!(["pack", d, tag, v]),
                Payload(d, v, _) => json!(["payload", d, v]),
                CheckedMath(d, op, a, b) => {
                    json!([format!("checked_{op:?}").to_lowercase(), d, a, b])
                }
                Get(d, r, i) => json!(["get", d, r.base, r.offset, r.len, i]),
                Jz(v, id) if unit.tagged.contains_key(v) => json!(["jz_tag", v, id]),
                Arg(dst, i) => json!(["arg", dst, i]),
                Const(dst, x, _) => json!(["const", dst, x]),
                Binary(dst, op, a, b) => json!([op.symbol(), dst, a, b]),
                Call(dst, name, args, _) => {
                    let mut row = vec![json!("call"), json!(dst), json!(name)];
                    row.extend(args.iter().map(|s| json!(s)));
                    Value::Array(row)
                }
                Copy(d, v) => json!(["copy", d, v]),
                Set(d, v) => json!(["set", d, v]),
                Jump(id) => json!(["jump", id]),
                Array(base, items) => json!(["array", base, items]),
                Slice(r, p, a, b) => {
                    json!(["slice", r.base, r.offset, r.len, p.offset, p.len, a, b])
                }
                Load(d, r, i) => json!(["load", d, r.base, r.offset, r.len, i]),
                Store(r, i, v) => json!(["store", r.base, r.offset, r.len, i, v]),
                Jz(slot, id) => json!(["jz", slot, id]),
                Label(id) => json!(["label", id]),
                Ret(slot) => json!(["ret", slot]),
            })
            .collect(),
    )
}

// In both ABIs bit 32 is the success/presence flag. The low 32 bits
// hold the payload, preserving every i32 value including INT_MIN.
fn data(r: &Region) -> String {
    if r.indirect {
        format!("v{}.p", r.base)
    } else {
        format!("a{}", r.base)
    }
}

fn c_type(tagged: bool) -> &'static str {
    if tagged { "unsigned long long" } else { "int" }
}

fn prototype(name: &str, result: &str, args: impl Iterator<Item = &'static str>) -> String {
    let mut args = args
        .enumerate()
        .map(|(i, t)| format!("{t} p{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    if args.is_empty() {
        args = "void".into();
    }
    format!("{result} sp_{name}({args})")
}

fn math_c(out: &mut String, d: Slot, op: Math, a: Slot, b: Slot) -> std::fmt::Result {
    let symbol = match op {
        Math::Add => "+",
        Math::Sub => "-",
        Math::Mul => "*",
        Math::Div => "/",
        Math::Rem => "%",
    };
    let error = op.error().code().unwrap();
    if matches!(op, Math::Div | Math::Rem) {
        // C evaluates only the selected conditional arm. Reject both trap
        // cases before evaluating / or %, including INT_MIN % -1.
        writeln!(
            out,
            "  unsigned long long v{d} = v{b} == 0 || (v{a} == -2147483648LL && v{b} == -1) ? {error}ULL : (1ULL << 32) | (unsigned)(v{a} {symbol} v{b});"
        )
    } else {
        writeln!(out, "  long long wide{d} = (long long)v{a} {symbol} v{b};")?;
        writeln!(
            out,
            "  unsigned long long v{d} = wide{d} < -2147483648LL || wide{d} > 2147483647LL ? {error}ULL : (1ULL << 32) | (unsigned)wide{d};"
        )
    }
}

// Numeric bytes keep quotes, NUL and assembly directives inert.
fn bytes(text: &str) -> String {
    text.bytes()
        .chain([0])
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn c11(unit: &Unit) -> String {
    let mut out = String::from("_Static_assert(sizeof(int) == 4, \"requires a 32-bit int\");\n");
    let wide = |v: &Slot| {
        unit.tagged.contains_key(v) || unit.numbers.contains_key(v) || unit.handles.contains(v)
    };
    let ty = |t: Type| {
        if t == Type::Str {
            "spy_text"
        } else if matches!(t, Type::Data(_)) {
            "spy_data"
        } else if t.memory() {
            "spy_mem"
        } else {
            c_type(t.tagged() || matches!(t, Type::Number(_) | Type::Handle(_)))
        }
    };
    let slot_ty = |s: &Slot| {
        if let Some(t) = unit.data.get(s) {
            ty(*t)
        } else if unit.memory.contains_key(s) {
            "spy_mem"
        } else {
            c_type(wide(s))
        }
    };
    if unit.numbers.values().any(|n| n.float()) {
        out.push_str("typedef union { unsigned bits; float value; } spy_f32;\ntypedef union { unsigned long long bits; double value; } spy_f64;\n");
    }
    if unit.data.values().any(|t| *t == Type::Str) {
        out.push_str("typedef struct { const unsigned char *p; int n; } spy_text;\n");
    }
    if !unit.data.is_empty() {
        out.push_str("typedef struct { int cells[4]; } spy_data;\n");
    }
    if !unit.memory.is_empty() {
        out.push_str("typedef struct { int *p; int n; } spy_mem;\nextern int *spy_rt_allocate(int, int);\nextern void spy_rt_release(int *, int);\n");
    }
    if unit.code.iter().any(|i| matches!(i, RegionStorage(..))) {
        out.push_str("typedef struct { void *data; int len, cap, limit; } spy_storage;\nextern int spy_rt_words(int,int,unsigned long long);\nextern unsigned long long spy_rt_region_new(spy_storage *,spy_mem,int,int);\nextern unsigned long long spy_rt_region_grow(unsigned long long,spy_mem,int,int,int);\n");
    }
    let mut declarations = BTreeSet::new();
    for inst in &unit.code {
        if let Call(d, callee, args, _) = inst {
            declarations.insert((
                callee,
                prototype(
                    callee,
                    slot_ty(d),
                    args.iter().map(|s| {
                        if crate::library::lookup(callee).is_some() && unit.numbers.contains_key(s)
                        {
                            "int"
                        } else {
                            slot_ty(s)
                        }
                    }),
                ),
            ));
        }
    }
    for (_, decl) in declarations {
        writeln!(out, "{decl};").unwrap();
    }
    writeln!(
        out,
        "{} {{",
        prototype(
            &unit.name,
            ty(unit.result),
            unit.params.iter().copied().map(ty)
        )
    )
    .unwrap();
    // Each argument already has a slot. C's unspecified argument evaluation
    // order cannot reorder nested SPython calls.
    for inst in &unit.code {
        match inst {
            Number(d,bits) => writeln!(out, "  unsigned long long v{d} = {bits}ULL;"),
            Binary(d,op,a,b) if unit.numbers.contains_key(a) => numeric::c(&mut out,unit.numbers[a],*d,*op,*a,*b),
            Text(d,text) => {
                writeln!(out,"  static const unsigned char text{d}[] = {{ {} }};",bytes(text)).unwrap();
                writeln!(out,"  spy_text v{d} = {{ text{d}, {} }};",text.len())
            }
            TextLen(d,v)=>writeln!(out,"  int v{d} = v{v}.n;"),
            StorageWords(d,k,c,old)=>{
                let h=old.map_or_else(||"0".into(),|x|format!("v{x}"));
                writeln!(out,"  int v{d} = spy_rt_words({k},v{c},{h});")
            }
            RegionStorage(d,k,c,b,Some(h),_)=>writeln!(out,"  unsigned long long v{d} = spy_rt_region_grow(v{h},v{b},v{c},v{},{k});",b+3),
            RegionStorage(d,_,c,b,None,_)=>writeln!(out,"  spy_storage header{d};\n  unsigned long long v{d} = spy_rt_region_new(&header{d},v{b},v{c},v{});",b+3),
            HandleValid(d,v)=>writeln!(out,"  int v{d} = v{v} != 0;"),
            TextValid(d,v)=>writeln!(out,"  int v{d} = v{v}.n >= 0;"),
            Aggregate(d, fields) => {
                let items = fields.iter().map(|v| format!("v{v}")).collect::<Vec<_>>().join(", ");
                writeln!(out, "  spy_data v{d} = {{{{{items}}}}};")
            }
            Project(d, v, i, _) => writeln!(out, "  int v{d} = v{v}.cells[{i}];"),
            Update(d, i, v) => writeln!(out, "  v{d}.cells[{i}] = v{v};"),
            Life(_) | Forget(_) | Retire(_) => Ok(()),
            Arena{cursor,..}=>writeln!(out,"  int v{cursor} = 0;"),
            Reset(_,cursor)=>writeln!(out,"  v{cursor} = 0;"),
            Bump{dst,base,cursor,start,count}=>arena_c(&mut out,*dst,*base,*cursor,*start,*count),
            Allocator(d, limit) => writeln!(out, "  int v{d} = v{limit};"),
            Allocate(d, alloc, n) => {
                writeln!(out, "  spy_mem v{d} = {{ spy_rt_allocate(v{n}, v{alloc}), v{n} }};").unwrap();
                writeln!(out, "  int v{} = v{d}.n;", d + 2).unwrap();
                writeln!(
                    out, "  int v{} = v{d}.p != 0 || (v{n} == 0 && v{alloc} >= 0);", d + 3
                )
            }
            Release(d) => writeln!(out, "  spy_rt_release(v{d}.p, v{d}.n);"),
            Describe(d, r) => {
                // Avoid pointer arithmetic on the null empty-buffer sentinel.
                let p = data(r);
                writeln!(
                    out, "  spy_mem v{d} = {{ v{0} ? {p} + v{0} : {p}, v{1} }};",
                    r.offset, r.len
                ).unwrap();
                writeln!(out, "  int v{} = v{d}.n;", d + 2)
            }
            Arg(dst, i) => {
                writeln!(out, "  {} v{dst} = p{i};", slot_ty(dst)).unwrap();
                if unit.memory.contains_key(dst) {
                    writeln!(out, "  int v{} = v{dst}.n;", dst + 2).unwrap();
                }
                Ok(())
            }
            Pack(d, tag, v) => writeln!(
                out, "  unsigned long long v{d} = ({}ULL << 32) | (unsigned)v{v};",
                u8::from(*tag)
            ),
            Payload(d,v,Type::Number(n)) => {
                if n.signed(){
                    writeln!(out,"  unsigned long long v{d} = (unsigned long long)((long long)(v{v} & 2147483647ULL) - (long long)(v{v} & 2147483648ULL));")
                }else{
                    writeln!(out,"  unsigned long long v{d} = (unsigned)v{v};")
                }
            }
            // Rebuild the signed word without an out-of-range unsigned-to-int cast.
            Payload(d, v, _) => writeln!(
                out, "  int v{d} = (int)(v{v} & 2147483647ULL) + ((v{v} & 2147483648ULL) ? (-2147483647 - 1) : 0);"
            ),
            Get(d, r, i) => writeln!(
                out, "  unsigned long long v{d} = v{i} >= 0 && v{i} < v{} ? (1ULL << 32) | (unsigned){}[v{} + v{i}] : 0ULL;",
                r.len, data(r), r.offset
            ),
            CheckedMath(d, op, a, b) => math_c(&mut out, *d, *op, *a, *b),
            Jz(v, id) if wide(v) => writeln!(out, "  if (!(v{v} >> 32)) goto b{id};"),
            Const(d,0,Type::Handle(_))=>writeln!(out,"  unsigned long long v{d} = 0;"),
            Const(dst, x, _) => writeln!(out, "  int v{dst} = {x};"),
            Binary(dst, op, a, b) => writeln!(out, "  int v{dst} = v{a} {} v{b};", op.symbol()),
            Call(dst, name, args, _) => {
                let args = args
                    .iter()
                    .map(|s| if crate::library::lookup(name).is_some() && unit.numbers.contains_key(s){
                        // Reconstruct the signed cell without narrowing a high u32.
                        format!("(int)(v{s} & 2147483647ULL) + ((v{s} & 2147483648ULL) ? (-2147483647 - 1) : 0)")
                    }else{format!("v{s}")})
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(out, "  {} v{dst} = sp_{name}({args});", slot_ty(dst)).unwrap();
                if unit.memory.contains_key(dst) {
                    writeln!(out, "  int v{} = v{dst}.n;", dst + 2).unwrap();
                }
                Ok(())
            }
            Copy(d, v) => writeln!(out, "  {} v{d} = v{v};", slot_ty(d)),
            Set(d, v) => writeln!(out, "  v{d} = v{v};"),
            Jump(id) => writeln!(out, "  goto b{id};"),
            Array(base, items) => {
                // C11 requires positive extents. No legal access can reach
                // the placeholder reserved for an empty array.
                writeln!(out, "  int a{base}[{}];", items.len().max(1)).unwrap();
                for (i, v) in items.iter().enumerate() {
                    writeln!(out, "  a{base}[{i}] = v{v};").unwrap();
                }
                Ok(())
            }
            Slice(r, p, a, b) => writeln!(
                out,
                "  int v{} = v{} + v{a};\n  int v{} = v{b} - v{a};",
                r.offset, p.offset, r.len
            ),
            Load(d, r, i) => writeln!(out, "  int v{d} = {}[v{} + v{i}];", data(r), r.offset),
            Store(r, i, v) => writeln!(out, "  {}[v{} + v{i}] = v{v};", data(r), r.offset),
            Jz(slot, id) => writeln!(out, "  if (!v{slot}) goto b{id};"),
            Label(id) => writeln!(out, "b{id}: ;"),
            Ret(slot) => writeln!(out, "  return v{slot};"),
        }
        .unwrap();
    }
    out.push_str("}\n");
    out
}

const REGS: [&str; 6] = ["edi", "esi", "edx", "ecx", "r8d", "r9d"];
const WIDE_REGS: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];
fn pair(slot: Slot) -> String {
    format!("QWORD PTR [rbp - {}]", 4 * (slot + 2))
}
fn mem(slot: usize) -> String {
    format!("DWORD PTR [rbp - {}]", 4 * (slot + 1))
}

// Place element zero at the lowest address so stack and mapped buffers
// share a positive four-byte stride across function calls.
fn address(out: &mut String, r: &Region) {
    if r.indirect {
        writeln!(out, "mov rdx, {}", pair(r.base)).unwrap();
    } else {
        writeln!(out, "lea rdx, [rbp - {}]", 4 * (r.base + r.capacity.max(1))).unwrap();
    }
}

fn indexed(out: &mut String, r: &Region, i: Slot) -> &'static str {
    address(out, r);
    writeln!(out, "mov ecx, {}\nadd ecx, {}", mem(r.offset), mem(i)).unwrap();
    "DWORD PTR [rdx + rcx*4]"
}

fn math_asm(out: &mut String, d: Slot, op: Math, a: Slot, b: Slot) -> std::fmt::Result {
    writeln!(out, "mov eax, {}\nmov ecx, {}", mem(a), mem(b))?;
    match op {
        Math::Add | Math::Sub | Math::Mul => {
            let opcode = match op {
                Math::Add => "add",
                Math::Sub => "sub",
                _ => "imul",
            };
            writeln!(out, "{opcode} eax, ecx\njo .Lerror{d}")?;
        }
        Math::Div | Math::Rem => {
            writeln!(
                out,
                "test ecx, ecx\njz .Lerror{d}\ncmp ecx, -1\njne .Ldivide{d}\ncmp eax, -2147483648\nje .Lerror{d}\n.Ldivide{d}:\ncdq\nidiv ecx"
            )?;
            if matches!(op, Math::Rem) {
                writeln!(out, "mov eax, edx")?;
            }
        }
    }
    writeln!(
        out,
        "mov {}, 1\nmov {}, eax\njmp .Ldone{d}",
        mem(d),
        mem(d + 1)
    )?;
    writeln!(
        out,
        ".Lerror{d}:\nmov {}, {}\n.Ldone{d}:",
        pair(d),
        op.error().code().unwrap()
    )
}

pub fn asm(unit: &Unit) -> String {
    let wide = |v: &Slot| {
        unit.tagged.contains_key(v) || unit.numbers.contains_key(v) || unit.handles.contains(v)
    };
    // System V requires a 16-byte aligned stack before a call. The saved
    // frame pointer balances the incoming return address.
    let size = (unit.slots * 4).next_multiple_of(16);
    let name = &unit.name;
    let mut out = format!(
        ".intel_syntax noprefix\n.text\n.global sp_{name}\nsp_{name}:\npush rbp\nmov rbp, rsp\nsub rsp, {size}\n"
    );
    for inst in &unit.code {
        match inst {
            Number(d, bits) => writeln!(out, "movabs rax, {bits}\nmov {}, rax", pair(*d)),
            Binary(d, op, a, b) if unit.numbers.contains_key(a) => {
                numeric::asm(&mut out, unit.numbers[a], *d, *op, *a, *b)
            }
            Text(d, text) => {
                writeln!(
                    out,
                    ".pushsection .rodata\n.Lstr{d}:\n.byte {}\n.popsection",
                    bytes(text)
                )
                .unwrap();
                writeln!(
                    out,
                    "lea rax, [rip + .Lstr{d}]\nmov {}, rax\nmov {}, {}",
                    pair(*d + 2),
                    pair(*d),
                    text.len()
                )
            }
            TextLen(d, v) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v + 1), mem(*d)),
            StorageWords(d,k,c,old)=>{
                let h=old.map_or_else(||"0".into(),pair);
                writeln!(out,"mov edi, {k}\nmov esi, {}\nmov rdx, {h}\ncall spy_rt_words\nmov {}, eax",mem(*c),mem(*d))
            }
            RegionStorage(d,k,c,b,old,_)=>{
                // rbp is 16-byte aligned. Leave the handle pair untouched.
                if let Some(h)=old{writeln!(out,"mov rdi, {}",pair(*h)).unwrap();}
                else {writeln!(out,"lea rdi, [rbp - {}]",4*((d+9)&!1)).unwrap();}
                let fun=if old.is_some(){"grow"}else{"new"};
                writeln!(out,"mov rsi, {}\nmov edx, {}\nmov ecx, {}\nmov r8d, {}\nmov r9d, {k}\ncall spy_rt_region_{fun}\nmov {}, rax",pair(*b),mem(*b+2),mem(*c),mem(*b+3),pair(*d))
            }
            HandleValid(d, v) => writeln!(
                out,
                "cmp {}, 0\nsetne al\nmovzx eax, al\nmov {}, eax",
                pair(*v),
                mem(*d)
            ),
            TextValid(d, v) => writeln!(
                out,
                "cmp {}, 0\nsetge al\nmovzx eax, al\nmov {}, eax",
                mem(*v + 1),
                mem(*d)
            ),
            // Slot numbers increase down the stack. Store cell zero at
            // the lowest address to match two consecutive SysV words.
            Aggregate(d, fields) => {
                for i in 0..4 {
                    if let Some(v) = fields.get(i) {
                        writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v), mem(*d + 3 - i))
                            .unwrap();
                    } else {
                        writeln!(out, "mov {}, 0", mem(*d + 3 - i)).unwrap();
                    }
                }
                Ok(())
            }
            Project(d, v, i, _) => {
                writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v + 3 - i), mem(*d))
            }
            Update(d, i, v) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v), mem(*d + 3 - i)),
            Copy(d, v) | Set(d, v) if unit.data.contains_key(d) => writeln!(
                out,
                "mov rax, {}\nmov {}, rax\nmov rax, {}\nmov {}, rax",
                pair(*v),
                pair(*d),
                pair(*v + 2),
                pair(*d + 2)
            ),
            Ret(v) if unit.data.contains_key(v) => writeln!(
                out,
                "mov rax, {}\nmov rdx, {}\nleave\nret",
                pair(*v + 2),
                pair(*v)
            ),
            Life(_) | Forget(_) | Retire(_) => Ok(()),
            Arena { cursor, .. } | Reset(_, cursor) => writeln!(out, "mov {}, 0", mem(*cursor)),
            Bump {
                dst,
                base,
                cursor,
                start,
                count,
            } => arena_asm(&mut out, *dst, *base, *cursor, *start, *count),
            Arg(dst, i) => {
                let reg = unit.params[..*i].iter().map(|t| t.words()).sum::<usize>();
                if unit.data.contains_key(dst) {
                    writeln!(
                        out,
                        "mov {}, {}\nmov {}, {}",
                        pair(*dst + 2),
                        WIDE_REGS[reg],
                        pair(*dst),
                        WIDE_REGS[reg + 1]
                    )
                } else if unit.memory.contains_key(dst) {
                    writeln!(
                        out,
                        "mov {}, {}\nmov {}, {}",
                        pair(*dst),
                        WIDE_REGS[reg],
                        mem(*dst + 2),
                        REGS[reg + 1]
                    )
                } else if wide(dst) {
                    writeln!(out, "mov {}, {}", pair(*dst), WIDE_REGS[reg])
                } else {
                    writeln!(out, "mov {}, {}", mem(*dst), REGS[reg])
                }
            }
            Allocator(d, l) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*l), mem(*d)),
            Allocate(d, a, n) => {
                writeln!(
                    out,
                    "mov edi, {}\nmov esi, {}\nmov {}, edi",
                    mem(*n),
                    mem(*a),
                    mem(*d + 2)
                )
                .unwrap();
                writeln!(out, "call spy_rt_allocate\nmov {}, rax", pair(*d)).unwrap();
                // The status bit is pointer != null || (n == 0 && limit >= 0).
                writeln!(out, "test rax, rax\nsetnz al\ncmp {}, 0\nsete cl", mem(*n)).unwrap();
                writeln!(out, "cmp {}, 0\nsetge dl\nand cl, dl\nor al, cl", mem(*a)).unwrap();
                writeln!(out, "movzx eax, al\nmov {}, eax", mem(*d + 3))
            }
            Release(d) => writeln!(
                out,
                "mov rdi, {}\nmov esi, {}\ncall spy_rt_release",
                pair(*d),
                mem(*d + 2)
            ),
            Describe(d, r) => {
                address(&mut out, r);
                writeln!(out, "mov ecx, {}\nlea rax, [rdx + rcx*4]", mem(r.offset)).unwrap();
                writeln!(
                    out,
                    "mov {}, rax\nmov eax, {}\nmov {}, eax",
                    pair(*d),
                    mem(r.len),
                    mem(*d + 2)
                )
            }
            Ret(v) if unit.memory.contains_key(v) => writeln!(
                out,
                "mov rax, {}\nmov edx, {}\nleave\nret",
                pair(*v),
                mem(*v + 2)
            ),
            Pack(d, tag, v) => writeln!(
                out,
                "mov {}, {}\nmov eax, {}\nmov {}, eax",
                mem(*d),
                u8::from(*tag),
                mem(*v + usize::from(unit.numbers.contains_key(v))),
                mem(*d + 1)
            ),
            Payload(d, v, Type::Number(n)) => {
                let op = if n.signed() { "movsxd rax" } else { "mov eax" };
                writeln!(out, "{op}, {}\nmov {}, rax", mem(*v + 1), pair(*d))
            }
            Payload(d, v, _) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v + 1), mem(*d)),
            CheckedMath(d, op, a, b) => math_asm(&mut out, *d, *op, *a, *b),
            Get(d, r, i) => {
                // A single unsigned comparison also rejects negative indices.
                writeln!(
                    out,
                    "mov {}, 0\nmov eax, {}\ncmp eax, {}\njae .Lmiss{d}",
                    pair(*d),
                    mem(*i),
                    mem(r.len)
                )
                .unwrap();
                let cell = indexed(&mut out, r, *i);
                writeln!(
                    out,
                    "mov eax, {cell}\nmov {}, eax\nmov {}, 1\n.Lmiss{d}:",
                    mem(*d + 1),
                    mem(*d)
                )
            }
            Ret(v) if wide(v) => writeln!(out, "mov rax, {}\nleave\nret", pair(*v)),
            Copy(d, v) | Set(d, v) if wide(d) => {
                writeln!(out, "mov rax, {}\nmov {}, rax", pair(*v), pair(*d))
            }
            Const(d,0,Type::Handle(_))=>writeln!(out,"mov {}, 0",pair(*d)),
            Const(dst, x, _) => writeln!(out, "mov {}, {x}", mem(*dst)),
            Binary(dst, op, a, b) => {
                writeln!(out, "mov eax, {}", mem(*a)).unwrap();
                let (instruction, condition) = match op {
                    Op::Add => ("add", None),
                    Op::Sub => ("sub", None),
                    Op::Mul => ("imul", None),
                    Op::Div => unreachable!("floating division handled above"),
                    Op::Lt => ("cmp", Some("l")),
                    Op::Le => ("cmp", Some("le")),
                    Op::Gt => ("cmp", Some("g")),
                    Op::Ge => ("cmp", Some("ge")),
                    Op::Eq => ("cmp", Some("e")),
                    Op::Ne => ("cmp", Some("ne")),
                };
                writeln!(out, "{instruction} eax, {}", mem(*b)).unwrap();
                // SETcc writes AL only. Zero extension makes the complete slot boolean.
                if let Some(cc) = condition {
                    writeln!(out, "set{cc} al\nmovzx eax, al").unwrap();
                }
                writeln!(out, "mov {}, eax", mem(*dst))
            }
            Call(dst, name, args, _) => {
                let mut i = 0;
                for slot in args {
                    if unit.data.contains_key(slot) {
                        writeln!(
                            out,
                            "mov {}, {}\nmov {}, {}",
                            WIDE_REGS[i],
                            pair(*slot + 2),
                            WIDE_REGS[i + 1],
                            pair(*slot)
                        )
                        .unwrap();
                        i += 2;
                        continue;
                    }
                    if unit.memory.contains_key(slot) {
                        writeln!(
                            out,
                            "mov {}, {}\nmov {}, {}",
                            WIDE_REGS[i],
                            pair(*slot),
                            REGS[i + 1],
                            mem(*slot + 2)
                        )
                        .unwrap();
                        i += 2;
                        continue;
                    }
                    let (reg, src) = if wide(slot) {
                        (WIDE_REGS[i], pair(*slot))
                    } else {
                        (REGS[i], mem(*slot))
                    };
                    writeln!(out, "mov {reg}, {src}").unwrap();
                    i += 1;
                }
                if unit.data.contains_key(dst) {
                    writeln!(
                        out,
                        "call sp_{name}\nmov {}, rax\nmov {}, rdx",
                        pair(*dst + 2),
                        pair(*dst)
                    )
                    .unwrap();
                    continue;
                }
                if unit.memory.contains_key(dst) {
                    writeln!(
                        out,
                        "call sp_{name}\nmov {}, rax\nmov {}, edx",
                        pair(*dst),
                        mem(*dst + 2)
                    )
                    .unwrap();
                    continue;
                }
                let (dest, reg) = if wide(dst) {
                    (pair(*dst), "rax")
                } else {
                    (mem(*dst), "eax")
                };
                writeln!(out, "call sp_{name}\nmov {dest}, {reg}")
            }
            Copy(d, v) | Set(d, v) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v), mem(*d)),
            Jump(id) => writeln!(out, "jmp .Lb{id}"),
            Array(base, items) => {
                for (i, v) in items.iter().enumerate() {
                    writeln!(
                        out,
                        "mov eax, {}\nmov {}, eax",
                        mem(*v),
                        mem(*base + items.len() - 1 - i)
                    )
                    .unwrap();
                }
                Ok(())
            }
            Slice(r, p, a, b) => writeln!(
                out,
                "mov eax, {}\nadd eax, {}\nmov {}, eax\nmov eax, {}\nsub eax, {}\nmov {}, eax",
                mem(p.offset),
                mem(*a),
                mem(r.offset),
                mem(*b),
                mem(*a),
                mem(r.len)
            ),
            Load(d, r, i) => {
                let cell = indexed(&mut out, r, *i);
                writeln!(out, "mov eax, {cell}\nmov {}, eax", mem(*d))
            }
            Store(r, i, v) => {
                let cell = indexed(&mut out, r, *i);
                writeln!(out, "mov eax, {}\nmov {cell}, eax", mem(*v))
            }
            Jz(slot, id) => writeln!(out, "cmp {}, 0\nje .Lb{id}", mem(*slot)),
            Label(id) => writeln!(out, ".Lb{id}:"),
            Ret(slot) => writeln!(out, "mov eax, {}\nleave\nret", mem(*slot)),
        }
        .unwrap();
    }
    out
}

// The callback is untrusted with respect to placement. Check available
// space by subtraction before forming a pointer or advancing the cursor.
fn arena_c(out: &mut String, d: Slot, b: Slot, c: Slot, p: Slot, n: Slot) -> std::fmt::Result {
    writeln!(out, "  int v{} = v{n};", d + 2)?;
    writeln!(
        out,
        "  int v{} = v{n} >= 0 && v{p} >= v{c} && v{p} <= v{b}.n && v{n} <= v{b}.n - v{p};",
        d + 3
    )?;
    writeln!(out, "  spy_mem v{d} = {{ 0, v{n} }};")?;
    writeln!(out, "  if (v{}) {{", d + 3)?;
    writeln!(out, "    v{d}.p = v{p} ? v{b}.p + v{p} : v{b}.p;")?;
    // Volatile stores keep this freestanding loop independent of libc.
    writeln!(
        out,
        "    for (int i = 0; i < v{n}; ++i) ((volatile int *)v{d}.p)[i] = 0;"
    )?;
    writeln!(out, "    v{c} = v{p} + v{n};\n  }}")
}

fn arena_asm(out: &mut String, d: Slot, b: Slot, c: Slot, p: Slot, n: Slot) -> std::fmt::Result {
    writeln!(
        out,
        "mov {}, 0\nmov {}, 0\nmov ecx, {}\nmov {}, ecx",
        pair(d),
        mem(d + 3),
        mem(n),
        mem(d + 2)
    )?;
    writeln!(out, "test ecx, ecx\njs .Lskip{d}\nmov eax, {}", mem(p))?;
    writeln!(out, "cmp eax, {}\njl .Lskip{d}", mem(c))?;
    writeln!(
        out,
        "mov edx, {}\nsub edx, eax\ncmp ecx, edx\njg .Lskip{d}",
        mem(b + 2)
    )?;
    writeln!(
        out,
        "mov rdi, {}\nlea rdi, [rdi + rax*4]\nmov {}, rdi",
        pair(b),
        pair(d)
    )?;
    writeln!(
        out,
        "add eax, ecx\nmov {}, eax\nxor eax, eax\nrep stosd",
        mem(c)
    )?;
    writeln!(out, "mov {}, 1\n.Lskip{d}:", mem(d + 3))
}
