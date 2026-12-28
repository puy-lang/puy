//! The `ir` dump (`docs/spec/bytecode.md` 5.1). The format of `puy check --dump ir` and of golden tests (`.ir`).

use super::*;
use crate::bytecode::{debug_units, op};
use crate::sema::dump::{const_value_text, var_kind_text};
use std::fmt::Write;

/// Version of the `ir` dump format (the first line).
const FORMAT_VERSION: u32 = 1;

/// Builds the `ir` dump. Each line ends with a single newline.
pub fn dump_ir(m: &Module) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "; puy ir {FORMAT_VERSION}");
    out.push_str(".global\n");
    for (i, g) in m.globals.iter().enumerate() {
        let _ = writeln!(out, "  g{i} {}: {}", g.name, m.types.name(g.ty));
    }
    for (i, f) in m.funcs.iter().enumerate() {
        function(&mut out, i, f, &m.types);
    }
    out
}

fn function(out: &mut String, index: usize, f: &Function, types: &TypeTable) {
    let _ = write!(out, ".func f{index} {} params={}", f.name, f.params);
    if let Some(o) = f.outer {
        let _ = write!(out, " outer=f{o}");
    }
    out.push('\n');
    if f.link {
        out.push_str("  .reg link\n");
    }
    for (i, v) in f.vars.iter().enumerate() {
        let name = if v.name.is_empty() { "-" } else { &v.name };
        let kind = var_kind_text(v.kind, v.is_for_var);
        // A local record expanded into registers, and its fields (`docs/design/records.md` 3.9)
        let expand = match v.expand {
            VarExpand::No => String::new(),
            VarExpand::Whole { first, count } => {
                format!(" expanded v{first}..v{}", first + count - 1)
            }
            VarExpand::Field { of } => format!(" field v{of}"),
        };
        let _ = writeln!(
            out,
            "  .reg v{i} {name}: {} {kind}{expand}",
            types.name(v.ty)
        );
    }
    for (i, t) in f.temps.iter().enumerate() {
        let ty = t.ty.map(|t| types.name(t)).unwrap_or_else(|| "-".into());
        let kind = match t.kind {
            TempKind::Value => "temp",
            TempKind::Inlined => "inlined",
            TempKind::Ref => "ref",
            TempKind::Lent => "lent",
            TempKind::State => "state",
            TempKind::Exception => "exception",
        };
        let _ = writeln!(out, "  .reg t{i}: {ty} {kind}");
    }
    for t in &f.tries {
        let kind = if t.finally { "finally" } else { "except" };
        let regs = match t.exc {
            Some(e) => format!("{}, {}", reg(t.reg), reg(e)),
            None => reg(t.reg),
        };
        let _ = writeln!(
            out,
            "  .try bb{}..bb{} {kind} bb{}..bb{} {regs}",
            t.body.0, t.body.1, t.handler.0, t.handler.1
        );
    }
    for (b, block) in f.blocks.iter().enumerate() {
        let _ = writeln!(out, "bb{b}:");
        let mut line = None;
        let mut set_line = |out: &mut String, l: u32| {
            if line != Some(l) {
                let _ = writeln!(out, "  .line {l}");
                line = Some(l);
            }
        };
        for inst in &block.insts {
            set_line(out, inst.line);
            // An intrinsic shows by its own name, without its number (`bytecode.md` 2.19)
            let (name, ops) = match &inst.kind {
                InstKind::Plain(ops) if inst.op == op::INTRINSIC => {
                    let (last, rest) = ops.split_last().expect("an intrinsic has its number");
                    let Operand::Imm(id) = last else {
                        unreachable!("the last operand of `Intrinsic` is its number")
                    };
                    let info = op::intr::info(*id as u32).expect("a known intrinsic");
                    (info.name, rest)
                }
                InstKind::Plain(ops) => (op_name(inst.op), &ops[..]),
                InstKind::Call { .. } => (op_name(inst.op), &[][..]),
            };
            let operands = match &inst.kind {
                InstKind::Plain(_) => ops
                    .iter()
                    .map(|o| operand(o, types))
                    .collect::<Vec<_>>()
                    .join(", "),
                InstKind::Call {
                    dst, callee, args, ..
                } => {
                    let dst = dst.map(reg).unwrap_or_else(|| "-".into());
                    let args: Vec<String> = args.iter().map(|a| reg(*a)).collect();
                    format!("{dst}, {}({})", operand(callee, types), args.join(", "))
                }
            };
            named(out, name, &operands);
        }
        set_line(out, block.term_line);
        match &block.term {
            Term::Jmp(t) => instruction(out, op::JMP, &format!("bb{t}")),
            Term::Branch {
                op,
                a,
                b,
                then,
                other,
            } => {
                let mut text = reg(*a);
                if let Some(b) = b {
                    let _ = write!(text, ", {}", reg(*b));
                }
                let _ = write!(text, ", bb{then}, bb{other}");
                instruction(out, *op, &text);
            }
            Term::BranchImm {
                op,
                a,
                imm,
                then,
                other,
            } => instruction(
                out,
                *op,
                &format!("{}, {imm}, bb{then}, bb{other}", reg(*a)),
            ),
            Term::ForLoop {
                counter,
                limit,
                delta,
                top,
                exit,
            } => instruction(
                out,
                if *delta > 0 {
                    op::FOR_LOOP_UP
                } else {
                    op::FOR_LOOP_DOWN
                },
                &format!("{}, {}, bb{top}, bb{exit}", reg(*counter), reg(*limit)),
            ),
            Term::Ret(r) => instruction(out, op::RET, &reg(*r)),
            Term::RetVoid => instruction(out, op::RET_VOID, ""),
            Term::Halt(r) => instruction(out, op::HALT, &reg(*r)),
            Term::Raise(r) => instruction(out, op::RAISE, &reg(*r)),
            Term::RaiseOuter(a, b) => {
                instruction(out, op::RAISE_OUTER, &format!("{}, {}", reg(*a), reg(*b)))
            }
            Term::EndFinally {
                state,
                next,
                targets,
            } => {
                let mut text = format!("{}, bb{next}", reg(*state));
                for t in targets {
                    let _ = write!(text, ", bb{t}");
                }
                instruction(out, op::END_FINALLY, &text);
            }
        }
    }
    // The list of managed registers (`lifetime.md` 3.8)
    if f.finally.is_empty() {
        out.push_str(".finally\n");
    } else {
        // A register counted by its contents (`TObject`) is marked (`docs/spec/objects.md` 15.2)
        let regs: Vec<String> = f
            .finally
            .iter()
            .map(|r| {
                let obj = f
                    .reg_type(*r)
                    .is_some_and(|t| types.slot_kind(t) == crate::bytecode::SLOT_OBJ);
                format!("{}{}", reg(*r), if obj { ":obj" } else { "" })
            })
            .collect();
        let _ = writeln!(out, ".finally {}", regs.join(", "));
    }
}

/// One instruction line: the name padded to 12 columns, then the operands (5).
fn instruction(out: &mut String, opc: u16, operands: &str) {
    named(out, op_name(opc), operands);
}

fn op_name(opc: u16) -> &'static str {
    op::info(opc)
        .expect("IR instructions use bytecode opcodes")
        .name
}

/// One instruction line with the name given.
fn named(out: &mut String, name: &str, operands: &str) {
    if operands.is_empty() {
        let _ = writeln!(out, "  {name}");
    } else {
        let _ = writeln!(out, "  {name:<12} {operands}");
    }
}

fn reg(r: Reg) -> String {
    match r {
        Reg::Var(n) => format!("v{n}"),
        Reg::Temp(n) => format!("t{n}"),
        Reg::Link => "link".into(),
    }
}

fn operand(o: &Operand, types: &TypeTable) -> String {
    match o {
        Operand::Type(t) => types.full_name(*t),
        Operand::ClassRef(t) => format!("class {}", types.full_name(*t)),
        Operand::TypeInfo(t) => format!("typeinfo {}", types.full_name(*t)),
        Operand::DebugType(t) => format!("debugtype {}", types.full_name(*t)),
        Operand::Agg(t, c) => format!("{} {}", types.full_name(*t), const_value_text(c, *t, types)),
        Operand::Reg(r) => reg(*r),
        Operand::Imm(v) | Operand::Int(v) => v.to_string(),
        Operand::FuncValue { func, add } => (i64::from(*func) + add).to_string(),
        Operand::Float(b) => crate::numfmt::f64_to_str(f64::from_bits(*b)),
        Operand::Str(units) => debug_units(units),
        Operand::U8(s) => format!(
            "utf8 {}",
            debug_units(&s.encode_utf16().collect::<Vec<_>>())
        ),
        Operand::Global(g) => format!("g{g}"),
        Operand::Func(f) => format!("f{f}"),
        Operand::Host(h) => format!("h{h}"),
        Operand::Ext(x) => format!("x{x}"),
        Operand::Virtual { index, name } => format!("{name}[{index}]"),
        Operand::Intf { method, name, .. } => format!("{name}[{method}]"),
        Operand::ResStr { name, text } => format!("{name} {}", debug_units(text)),
    }
}
