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
