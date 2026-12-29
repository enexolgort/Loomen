//! Cross-module tests: language, graph, cooking and every image shader on a real GPU.
use crate::{data::*, engine::*, gpu::Gpu, graph::*, ops, py};
fn eng() -> Engine { let mut e = Engine::new(Gpu::headless().expect("GPU")); e.offline = true; e }
fn ev(e: &mut Engine, s: &str) -> String { match e.eval(ROOT, s) { Ok(v) => HostCx { e, me: ROOT }.show(&v), Err(x) => format!("ERR {x}") } }

#[test] fn language() {
    let mut e = eng();
    for (a, b) in [("1+2*3", "7"), ("2**3**2", "512"), ("-2**2", "-4"), ("7//2", "3"), ("-7//2", "-4"), ("-7%3", "2"), ("7/2", "3.5"), ("1<2<3", "True"), ("'a'+'b'*2", "abb"), ("[x*x for x in range(4) if x%2]", "[1, 9]"),
        ("'%.2f|%s' % (1.5,'q')", "1.50|q"), ("f'{3.14159:.2f} {1+1}'", "3.14 2"), ("max([3,9,2])", "9"), ("sorted([3,1,2],reverse=True)", "[3, 2, 1]"), ("'hello'[1:3]", "el"), ("'abc'[::-1]", "cba"), ("[1,2,3][-1]", "3"),
        ("{'a':1}['a']", "1"), ("5 if 0 else 6", "6"), ("(lambda a,b=2:a*b)(4)", "8"), ("round(math.sin(math.pi/2),3)", "1.0"), ("not 1 == 2", "True"), ("3 in [1,2,3]", "True"), ("remap(5,0,10,0,100)", "50.0"), ("len('héé')", "3"), ("sum([1,2])+0.5", "3.5"), ("1/0", "ERR division by zero")] { assert_eq!(ev(&mut e, a), b, "{a}"); }
    e.run(ROOT, "def fib(n):\n    if n < 2:\n        return n\n    return fib(n-1)+fib(n-2)\nt=0\nfor i in range(10):\n    if i==8: break\n    t += fib(i)\nd={}\nd['k']=[1,2]\nd['k'].append(t)\nprint(d, t)\ntry:\n    x = 1/0\nexcept Exception as err:\n    print('caught', err)\nwhile True:\n    t -= 1\n    if t < 0: break\nprint(t)").unwrap();
    let l: Vec<_> = e.log.iter().map(|x| x.1.clone()).collect(); assert_eq!(l, ["{'k': [1, 2, 33]} 33", "caught line 14: division by zero", "-1"]);
    assert!(e.run(ROOT, "while True:\n  pass").unwrap_err().contains("too long"));
    assert!(e.run(ROOT, "def f():\n  return f()\nf()").unwrap_err().contains("recursion"));
    for bad in ["(", "1 +", "'abc", "[1,2", "f'{'", "a b", "if", "((((", "x = ", "def f(:\n pass", "\"\\", "🐾", "[:::::]"] { assert!(e.run(ROOT, bad).is_err(), "{bad}"); }
    let deep = "(".repeat(5000); assert!(py::parse_expr(&deep).is_err());
}
#[test] fn graph_ops() {
    let mut e = eng();
    let a = e.g.create(ROOT, "noise_image", None, [0.0; 2]).unwrap(); let b = e.g.create(ROOT, "level", None, [200.0, 0.0]).unwrap(); let c = e.g.create(ROOT, "blur", None, [400.0, 0.0]).unwrap();
    e.g.connect(a, 0, b, 0).unwrap(); e.g.connect(b, 0, c, 0).unwrap();
    assert!(e.g.connect(c, 0, b, 0).is_err(), "loops are refused");
    e.g.nodes.get_mut(&b).unwrap().param_mut("gamma").unwrap().expr = Some("1 + 1".into());
    let s = e.g.save(); let (g, w) = Graph::load(&s).unwrap(); assert!(w.is_empty()); assert_eq!(g.save(), s);
    let k = e.g.collapse(&[b]).unwrap(); assert_eq!(e.g.max_inputs(k), 1); assert_eq!(e.g.nodes[&c].inputs[0].unwrap().node, k);
    e.step(1.0 / 60.0); assert!(matches!(e.output(c, 0), Out::Image(_)), "{:?}", e.error(c));
    let d = e.g.copy(&[k]); let p = e.g.paste(ROOT, &d, [10.0, 10.0]).unwrap(); assert_eq!(e.g.nodes[&p[0]].children.len(), 3); assert_ne!(e.g.nodes[&p[0]].name, e.g.nodes[&k].name);
    e.g.delete(k); assert!(e.g.get(b).is_none() && e.g.nodes[&c].inputs.is_empty());
    assert!(Graph::load("{}").is_err());
}
#[test] fn cooking_is_lazy() {
    let mut e = eng();
    let a = e.g.create(ROOT, "constant_image", None, [0.0; 2]).unwrap(); let b = e.g.create(ROOT, "level", None, [0.0; 2]).unwrap(); e.g.connect(a, 0, b, 0).unwrap();
    for _ in 0..5 { e.step(1.0 / 60.0); e.output(b, 0); e.finish(); }
    assert_eq!((e.rt[&a].cooks, e.rt[&b].cooks), (1, 1));
    e.g.nodes.get_mut(&a).unwrap().set("colorr", Value::Num(0.25)); e.step(1.0 / 60.0);
    let Out::Image(t) = e.output(b, 0) else { panic!() }; assert_eq!(e.rt[&b].cooks, 2);
    let p = e.gpu.read(&t).unwrap()[0]; assert!((p[0] - 0.25).abs() < 0.01 && (p[1] - 1.0).abs() < 0.01, "{p:?}");
    e.run(ROOT, "op('/').create('level','q').connect(op('constant_image1'))\nop('q').par.invert = 1\nop('q').par.gamma.expr = 'op(\"level1\").par.bright * 1'").unwrap();
    e.step(1.0 / 60.0); assert_eq!(ev(&mut e, "[round(v,2) for v in op('q').sample(u=0.5,v=0.5)]"), "[0.75, 0.0, 0.0, 1.0]");
    e.run(ROOT, "op('level1').par.bright.expr = 'op(\"q\").par.gamma'").unwrap(); e.step(1.0 / 60.0); assert!(ev(&mut e, "op('q').par.gamma.val").contains("loop"));
}
#[test] fn every_image_op_cooks() {
    let mut e = eng(); let mut bad = vec![];
    let src = e.g.create(ROOT, "noise_image", Some("src"), [0.0; 2]).unwrap();
    for d in ops::all().iter().filter(|d| d.family == Family::Image && d.in_family.is_none()) {
        if matches!(d.ty, "select_image" | "feedback" | "movie_in" | "camera_in" | "gltf_image" | "panel_image" | "render" | "render_pass" | "depth_image" | "ssao" | "render_panorama" | "stream_in") { continue; }
        let id = e.g.create(ROOT, d.ty, None, [0.0; 2]).unwrap();
        for i in 0..d.max_in.min(4) { e.g.connect(src, 0, id, i).unwrap(); }
        for n in ["resw", "resh"] { e.g.nodes.get_mut(&id).unwrap().set(n, Value::Num(64.0)); }
        e.step(1.0 / 60.0); let o = e.output(id, 0);
        match (e.error(id), o) { (Some(x), _) => bad.push(format!("{}: {x}", d.ty)), (None, Out::Image(t)) => { let p = e.gpu.read(&t).unwrap(); if p.iter().flatten().any(|v| !v.is_finite()) { bad.push(format!("{}: NaN", d.ty)); } } _ => bad.push(format!("{}: no image", d.ty)) }
        e.finish();
    }
    assert!(bad.is_empty(), "{}", bad.join("\n---\n"));
}
#[test] fn shader_errors_point_at_user_lines() {
    let mut e = eng(); let s = e.g.create(ROOT, "shader", None, [0.0; 2]).unwrap();
    let n = e.g.nodes.get_mut(&s).unwrap(); n.add_custom("wob", "float").unwrap(); n.text = "fn image(uv: vec2f) -> vec4f {\n  let a = 1.0;\n  return vec4f(p.wob, nope, a, 1.0);\n}".into();
    e.step(0.016); e.output(s, 0); let m = e.error(s).unwrap().to_string(); assert!(m.contains("line 3"), "{m}");
    e.g.nodes.get_mut(&s).unwrap().text = "fn image(uv: vec2f) -> vec4f { return vec4f(p.wob + 0.5, uv, 1.0); }".into(); e.step(0.016); e.output(s, 0); assert_eq!(e.error(s), None);
}
#[test] fn feedback_accumulates() {
    let mut e = eng();
    e.run(ROOT, "r=op('/')\nk=r.create('constant_image','k',colorr=0.1,colorg=0,colorb=0,resw=8,resh=8)\nz=r.create('constant_image','z',colorr=0,colorg=0,colorb=0,resw=8,resh=8)\nf=r.create('feedback','f',target='c')\nf.connect(z)\nc=r.create('composite','c',operation='add')\nc.connect(f,0)\nc.connect(k,1)").unwrap();
    let c = e.g.resolve(ROOT, "c").unwrap();
    for _ in 0..5 { e.step(1.0 / 60.0); e.output(c, 0); e.finish(); }
    e.step(1.0 / 60.0); let Out::Image(t) = e.output(c, 0) else { panic!("{:?}", e.error(c)) }; let v = e.gpu.read(&t).unwrap()[0][0]; assert!(v > 0.45, "{v}");
}

/// Every shader in the prompt people hand to other assistants has to work as written.
#[test] fn shader_prompt_examples_run() {
    let doc = include_str!("../docs/shader-prompt.md"); let codes: Vec<&str> = doc.split("```wgsl\n").skip(1).map(|s| s.split("```").next().unwrap()).collect(); assert!(codes.len() >= 4);
    let mut e = Engine::new(crate::gpu::Gpu::headless().unwrap()); e.offline = true; e.run(ROOT, "op('/').create('noise_image', 'n', resw=64, resh=64)\nop('/').create('shader', 's', resw=64, resh=64, passes=2)\nop('/s').connect(op('/n'))").unwrap();
    let s = e.g.resolve(ROOT, "/s").unwrap();
    for c in codes { let n = e.g.nodes.get_mut(&s).unwrap(); n.text = c.into(); n.touched += 1; e.step(0.5); let o = e.output(s, 0); assert!(e.error(s).is_none(), "{}\n{c}", e.error(s).unwrap()); let Out::Image(t) = o else { panic!("no image") }; let px = e.gpu.read(&t).unwrap(); assert!(px.iter().flatten().all(|x| x.is_finite()), "{c}"); let l: Vec<f32> = px.iter().map(|x| x[0] + x[1] + x[2]).collect(); assert!(l.iter().fold(f32::MIN, |a, b| a.max(*b)) - l.iter().fold(f32::MAX, |a, b| a.min(*b)) > 0.1, "a flat picture:\n{c}"); }
}

/// Writes examples/atlas: one project per family with every operator in it, wired and grouped. Run it after adding operators:
/// `cargo test write_atlas -- --ignored`
#[test] #[ignore] fn write_atlas() {
    { let mut e = eng(); e.project_dir = "examples/atlas".into(); e.run(ROOT, include_str!("../examples/atlas/models.py")).unwrap(); e.step(0.1); for n in ["out", "obj"] { let i = e.g.resolve(ROOT, n).unwrap(); e.pulse(i, "write"); } for _ in 0..20 { e.step(0.1); std::thread::sleep(std::time::Duration::from_millis(20)); } for f in ["shapes.glb", "shapes.obj"] { assert!(e.project_dir.join(f).exists(), "{f}: {:?}", e.log); } }
    let settings: Vec<Vec<String>> = std::fs::read_to_string("examples/atlas/settings.txt").unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| l.split_whitespace().map(String::from).collect()).collect();
    let mut total = 0; let mut bad = String::new();
    for f in [Family::Image, Family::Signal, Family::Mesh, Family::Points, Family::Data, Family::Material, Family::Component] {
        let mut e = eng(); e.project_dir = "examples/atlas".into(); let name = f.name().to_lowercase();
        // Sources, one frame at the top.
        e.run(ROOT, &std::fs::read_to_string("examples/atlas/sources.py").unwrap()).unwrap();
        let src = |e: &Engine, n: &str| e.g.resolve(ROOT, n); let mut groups: Vec<(&str, Vec<&ops::OpDef>)> = vec![];
        for d in ops::all().iter().filter(|d| d.family == f && d.ty != "annotation") { match groups.iter_mut().find(|g| g.0 == d.group) { Some(g) => g.1.push(d), None => groups.push((d.group, vec![d])) } }
        let (cw, ch, cols) = (170.0f32, 130.0f32, 6usize); let mut tall = [0.0f32; 3]; let mut made = vec![];
        for (g, defs) in groups {
            // The shortest of three columns gets the next group.
            let c = (0..3).min_by(|a, b| tall[*a].total_cmp(&tall[*b])).unwrap(); let (x0, y0) = (c as f32 * (cols as f32 * cw + 90.0), tall[c]);
            let a = e.g.create(ROOT, "annotation", None, [x0, y0]).unwrap(); let n = e.g.nodes.get_mut(&a).unwrap(); n.size = [cols as f32 * cw + 20.0, 100.0]; n.set("title", Value::Str(format!("{}: {g}", f.name()))); n.set("size", Value::Num(22.0));
            // Each frame fetches its own copy of what its operators need, so that wires stay short.
            let mut local: std::collections::HashMap<&str, NodeId> = Default::default(); let mut at = 0;
            for d in &defs {
                let fam = d.in_family.unwrap_or(d.family); let pick: &[&'static str] = match fam { Family::Image => &["picture", "shapes", "slope"], Family::Signal => &["waves", "steps", "waves"], Family::Mesh => &["solid", "small", "solid"], Family::Points => &["dots", "few", "dots"], Family::Data => &["cells", "words", "cells"], _ => &[] };
                let mut wires = vec![]; for k in 0..d.max_in.min(3).min(d.min_in.max(1)) { if let Some(s) = pick.get(k) { wires.push(*s); } }
                if let Some(l) = settings.iter().find(|l| l[0] == d.ty && l[1] == "<") { wires = l[2..].iter().map(|s| s.as_str()).collect::<Vec<_>>().into_iter().map(|s| &*s.to_string().leak()).collect(); }
                for s in &wires { if !local.contains_key(s) { let o = src(&e, s).unwrap(); let sel = format!("select_{}", e.g.nodes[&o].family().name().to_lowercase()); let i = e.g.create(ROOT, &sel, Some(&format!("{s}_{c}_{}", tall[c] as i32)), [x0 + 20.0 + (at % cols) as f32 * cw, y0 + 48.0 + (at / cols) as f32 * ch]).unwrap(); e.g.nodes.get_mut(&i).unwrap().set("op", Value::Str(s.to_string())); local.insert(s, i); at += 1; } }
                let id = e.g.create(ROOT, d.ty, Some(d.ty), [x0 + 20.0 + (at % cols) as f32 * cw, y0 + 48.0 + (at / cols) as f32 * ch]).unwrap(); made.push(id); total += 1; at += 1;
                for (k, s) in wires.iter().enumerate() { let _ = e.g.connect(local[s], 0, id, k); }
            }
            let rows = at.div_ceil(cols); e.g.nodes.get_mut(&a).unwrap().size[1] = rows as f32 * ch + 50.0; tall[c] += rows as f32 * ch + 100.0;
        }
        for l in std::fs::read_to_string("examples/atlas/settings.txt").unwrap().lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&str> = l.split_whitespace().collect(); let Some(id) = src(&e, w[0]).filter(|i| made.contains(i)) else { continue };
            if w[1] == "<" { continue; }
            else if w[1] == "bypass" { e.g.nodes.get_mut(&id).unwrap().bypass = true; }
            else { let p = e.g.nodes.get_mut(&id).unwrap(); let p = p.param_mut(w[1]).unwrap_or_else(|| panic!("{l}")); p.value = Value::Str(w[2].into()); }
        }
        for _ in 0..40 { e.step(1.0 / 60.0); for i in &made { e.output(*i, 0); } e.finish(); }
        for i in &made { if let Some(x) = e.error(*i) { bad += &format!("{:<10} {:<20} {}\n", f.name(), e.g.nodes[i].ty.ty, x.lines().next().unwrap_or("")); } }
        e.g.kit = e.g.guess_kit(); std::fs::write(format!("examples/atlas/{name}.petd"), e.g.save()).unwrap();
    }
    // The modules of a LoomenGrid live inside one.
    let mut e = eng(); let g = e.g.create(ROOT, "loomengrid", None, [0.0; 2]).unwrap(); let mods: Vec<_> = ops::all().iter().filter(|d| d.family == Family::Grid).collect(); let mut groups: Vec<&str> = vec![]; for d in &mods { if !groups.contains(&d.group) { groups.push(d.group); } }
    let mut y = 0.0; for n in groups { let of: Vec<_> = mods.iter().filter(|d| d.group == n).collect(); let rows = of.len().div_ceil(6); let a = e.g.create(g, "annotation", None, [0.0, y]).unwrap(); let k = e.g.nodes.get_mut(&a).unwrap(); k.size = [1040.0, rows as f32 * 130.0 + 50.0]; k.set("title", Value::Str(n.into())); k.set("size", Value::Num(22.0));
        for (i, d) in of.iter().enumerate() { e.g.create(g, d.ty, None, [20.0 + (i % 6) as f32 * 170.0, y + 48.0 + (i / 6) as f32 * 130.0]).unwrap(); total += 1; } y += rows as f32 * 130.0 + 100.0; }
    e.g.kit = crate::graph::Kit::Grid; std::fs::write("examples/atlas/grid.petd", e.g.save()).unwrap();
    println!("{total} operators\n{bad}");
}
/// The atlas has to keep up with the catalogue.
#[test] fn atlas_shows_every_operator() {
    let mut seen = std::collections::HashSet::new();
    for f in std::fs::read_dir("examples/atlas").unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "petd")) { let (g, w) = crate::graph::Graph::load(&std::fs::read_to_string(f.path()).unwrap()).unwrap(); assert!(w.is_empty(), "{w:?}"); seen.extend(g.nodes.values().map(|n| n.ty.ty)); }
    let missing: Vec<&str> = ops::all().iter().map(|d| d.ty).filter(|t| !seen.contains(t)).collect(); assert!(missing.is_empty(), "run write_atlas again, missing: {missing:?}");
}

#[test] fn unchanged_text_is_not_drawn_again() {
    let mut e = eng(); e.run(ROOT, "t = op('/').create('typewriter', 'typing')\nx = op('/').create('text_image', 'x', text='one', size=40)").unwrap(); let x = e.g.resolve(ROOT, "x").unwrap();
    let mut look = |e: &mut Engine| { e.step(0.1); match e.output(x, 0) { Out::Image(t) => t, _ => panic!("{:?}", e.error(x)) } };
    let a = look(&mut e); e.g.get_mut(x).unwrap().touched += 1; assert!(std::sync::Arc::ptr_eq(&a, &look(&mut e))); e.run(ROOT, "op('x').par.text = 'two'").unwrap(); let b = look(&mut e); assert!(!std::sync::Arc::ptr_eq(&a, &b)); assert_ne!(e.gpu.read_rgba8(&a).unwrap(), e.gpu.read_rgba8(&b).unwrap());
}

#[test] fn scripts_build_whole_projects() {
    let mut e = eng(); e.run(ROOT, "op('/').kit = 'grid'\nn = op('/').create('annotation', 'n', title='Hello', w=700, h=320)\nn.h = n.h + 10").unwrap(); let n = e.g.resolve(ROOT, "n").unwrap(); assert_eq!((e.g.kit, e.g.nodes[&n].size), (Kit::Grid, [700.0, 330.0]));
    let (g, _) = Graph::load(&e.g.save()).unwrap(); assert_eq!((g.kit, g.nodes[&n].size), (Kit::Grid, [700.0, 330.0])); assert!(e.run(ROOT, "op('/').kit = 'piano'").is_err());
}
#[test] fn adding_keeps_pictures_solid() {
    let mut e = eng(); e.run(ROOT, "R = {'res': 'custom', 'resw': 8, 'resh': 8, 'format': '32-bit'}\na = op('/').create('constant_image', 'a', colorr=0.4, colorg=0.4, colorb=0.4, colora=1, **R)\ns = op('/').create('composite', 's', operation='add', **R)\ns.connect(a, 0)\ns.connect(a, 1)\nm = op('/').create('composite', 'm', operation='multiply', **R)\nm.connect(s, 0)\nm.connect(a, 1)").unwrap();
    let px = |e: &mut Engine, n: &str| { let id = e.g.resolve(ROOT, n).unwrap(); match e.output(id, 0) { Out::Image(t) => e.gpu.read(&t).unwrap()[9], _ => panic!("{n}: {:?}", e.error(id)) } };
    e.step(0.1); let (s, m) = (px(&mut e, "s"), px(&mut e, "m")); assert!((s[0] - 0.8).abs() < 0.01 && (s[3] - 1.0).abs() < 0.01, "{s:?}"); assert!((m[0] - 0.32).abs() < 0.01 && (m[3] - 1.0).abs() < 0.01, "{m:?}");
}

#[test] fn pictures_come_back_the_right_way_up_and_in_straight_colours() {
    for f in ["8-bit", "16-bit", "32-bit"] {
        let mut e = eng(); e.run(ROOT, &format!("e = op('/').create('expression_image', 'e', res='custom', resw=33, resh=21, format='{f}', red='x * 0.5 + 0.5', green='y', blue='0.25', alpha='0.4 + 0.6 * step(0.0, x)')")).unwrap(); let id = e.g.resolve(ROOT, "e").unwrap(); e.step(0.1); let Out::Image(t) = e.output(id, 0) else { panic!("{:?}", e.error(id)) };
        let want: Vec<f32> = e.gpu.read(&t).unwrap().iter().flat_map(|c| { let a = c[3].clamp(0.0, 1.0); let k = if a > 0.0 { 1.0 / a } else { 1.0 }; [c[0] * k, c[1] * k, c[2] * k, a].map(|v| v.clamp(0.0, 1.0) * 255.0) }).collect();
        let got = e.gpu.read_rgba8(&t).unwrap(); assert_eq!(got.len(), 33 * 21 * 4); assert!(got.iter().zip(&want).all(|(g, w)| (*g as f32 - w).abs() < 0.6), "{f}"); assert!(got.chunks(4).any(|c| c != &got[..4]), "not one flat colour");
    }
}
