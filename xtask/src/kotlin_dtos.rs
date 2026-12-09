//! `cargo xtask kotlin-dtos`: writes the Android app's data classes from the Rust DTOs, so the JSON the engine sends
//! and what Kotlin reads can never disagree. Rust is the one source: the desktop's TypeScript comes from it through
//! ts-rs, the Kotlin through this. A test fails when the Kotlin file is not what the Rust would give.
//!
//! It reads the exported DTOs (`#[ts(export)]`) of the runtime crate and follows serde's rules for the shapes they use:
//! structs with named fields (`rename_all = "camelCase"`), enums of unit variants (strings), and internally tagged
//! enums (`tag = "..."`, whose `rename_all` renames the variants but not the fields inside them). Anything else is
//! refused with the type's name, rather than written wrong.

use std::fmt::Write as _;
use syn::{Attribute, Fields, GenericArgument, Item, PathArguments, Type};

/// The Rust files whose exported DTOs the Android app reads.
pub const SOURCES: [&str; 2] = [
    "crates/runtime/src/dto.rs",
    "crates/runtime/src/list_import.rs",
];

/// Where the Kotlin goes.
pub const OUTPUT: &str = "android/engine/src/main/kotlin/dev/pyxee/engine/Dtos.kt";

#[derive(Default)]
struct Serde {
    rename_all_camel: bool,
    tag: Option<String>,
}

fn serde_attrs(attrs: &[Attribute]) -> Result<Serde, String> {
    let mut out = Serde::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            let value: syn::LitStr = meta.value()?.parse()?;
            if meta.path.is_ident("rename_all") {
                if value.value() != "camelCase" {
                    return Err(meta.error("only rename_all = \"camelCase\" is supported"));
                }
                out.rename_all_camel = true;
            } else if meta.path.is_ident("tag") {
                out.tag = Some(value.value());
            } else {
                return Err(meta.error("unsupported serde attribute"));
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn exported(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("ts")
            && a.meta
                .require_list()
                .is_ok_and(|l| l.tokens.to_string() == "export")
    })
}

fn docs(attrs: &[Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => Some(s.value().trim().to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn kdoc(out: &mut String, indent: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let _ = writeln!(out, "{indent}/**");
    for l in lines {
        // `*/` inside a comment would end it.
        let l = l.replace("*/", "* /");
        if l.is_empty() {
            let _ = writeln!(out, "{indent} *");
        } else {
            let _ = writeln!(out, "{indent} * {l}");
        }
    }
    let _ = writeln!(out, "{indent} */");
}

/// `snake_case` to `camelCase`, as serde's `rename_all = "camelCase"` does.
#[must_use]
pub fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in snake.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `PascalCase` (a variant) to `camelCase` (its serde name).
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_lowercase().collect::<String>() + c.as_str()
    })
}

const KOTLIN_KEYWORDS: [&str; 28] = [
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

fn ident(name: &str) -> String {
    if KOTLIN_KEYWORDS.contains(&name) {
        format!("`{name}`")
    } else {
        name.to_string()
    }
}

fn generic(segment: &syn::PathSegment) -> Option<&Type> {
    match &segment.arguments {
        PathArguments::AngleBracketed(a) => a.args.iter().find_map(|g| match g {
            GenericArgument::Type(t) => Some(t),
            _ => None,
        }),
        _ => None,
    }
}

/// The Kotlin type of a field, and whether it may be missing (an `Option`).
fn kotlin_type(ty: &Type) -> Result<(String, bool), String> {
    let Type::Path(p) = ty else {
        return Err(format!("unsupported type {}", quote_type(ty)));
    };
    let seg = p.path.segments.last().ok_or("empty type path")?;
    let name = seg.ident.to_string();
    let plain = |k: &str| Ok((k.to_string(), false));
    match name.as_str() {
        "String" => plain("String"),
        "bool" => plain("Boolean"),
        "u8" | "u16" | "i8" | "i16" | "i32" => plain("Int"),
        // u32 does not fit an Int; the others are 64-bit.
        "u32" | "u64" | "i64" | "usize" | "isize" => plain("Long"),
        "f32" => plain("Float"),
        "f64" => plain("Double"),
        "Option" => {
            let inner = generic(seg).ok_or("Option without a type")?;
            let (k, _) = kotlin_type(inner)?;
            Ok((format!("{k}?"), true))
        }
        "Vec" => {
            let inner = generic(seg).ok_or("Vec without a type")?;
            let (k, _) = kotlin_type(inner)?;
            Ok((format!("List<{k}>"), false))
        }
        _ if seg.arguments.is_none() => plain(&name),
        _ => Err(format!("unsupported type {}", quote_type(ty))),
    }
}

fn quote_type(ty: &Type) -> String {
    use quote::ToTokens as _;
    ty.to_token_stream().to_string()
}

/// The constructor parameters of a class: `json_name` decides whether a `@SerialName` is needed.
fn parameters(
    out: &mut String,
    indent: &str,
    fields: &syn::FieldsNamed,
    rename_camel: bool,
) -> Result<(), String> {
    for f in &fields.named {
        let rust = f.ident.as_ref().ok_or("unnamed field")?.to_string();
        let json = if rename_camel {
            camel(&rust)
        } else {
            rust.clone()
        };
        let kotlin = camel(&rust);
        let (ty, optional) = kotlin_type(&f.ty).map_err(|e| format!("field {rust}: {e}"))?;
        kdoc(out, indent, &docs(&f.attrs));
        let rename = if json == kotlin {
            String::new()
        } else {
            format!("@SerialName(\"{json}\") ")
        };
        let default = if optional { " = null" } else { "" };
        let _ = writeln!(
            out,
            "{indent}{rename}val {}: {ty}{default},",
            ident(&kotlin)
        );
    }
    Ok(())
}

fn item_struct(out: &mut String, s: &syn::ItemStruct) -> Result<(), String> {
    let name = s.ident.to_string();
    let serde = serde_attrs(&s.attrs).map_err(|e| format!("{name}: {e}"))?;
    if serde.tag.is_some() {
        return Err(format!("{name}: a tag on a struct is not supported"));
    }
    kdoc(out, "", &docs(&s.attrs));
    let _ = writeln!(out, "@Serializable");
    match &s.fields {
        Fields::Named(fields) if !fields.named.is_empty() => {
            let _ = writeln!(out, "data class {name}(");
            parameters(out, "  ", fields, serde.rename_all_camel)
                .map_err(|e| format!("{name}: {e}"))?;
            let _ = writeln!(out, ")");
        }
        Fields::Named(_) | Fields::Unit => {
            let _ = writeln!(out, "data object {name}");
        }
        Fields::Unnamed(_) => return Err(format!("{name}: tuple structs are not supported")),
    }
    out.push('\n');
    Ok(())
}

fn item_enum(out: &mut String, e: &syn::ItemEnum) -> Result<(), String> {
    let name = e.ident.to_string();
    let serde = serde_attrs(&e.attrs).map_err(|err| format!("{name}: {err}"))?;
    let variant_name = |v: &syn::Variant| {
        let n = v.ident.to_string();
        if serde.rename_all_camel {
            lower_first(&n)
        } else {
            n
        }
    };
    kdoc(out, "", &docs(&e.attrs));
    match &serde.tag {
        None => {
            if e.variants.iter().any(|v| !matches!(v.fields, Fields::Unit)) {
                return Err(format!(
                    "{name}: an untagged enum with data is not supported"
                ));
            }
            let _ = writeln!(out, "@Serializable\nenum class {name} {{");
            for v in &e.variants {
                kdoc(out, "  ", &docs(&v.attrs));
                let _ = writeln!(out, "  @SerialName(\"{}\") {},", variant_name(v), v.ident);
            }
            let _ = writeln!(out, "}}\n");
        }
        Some(tag) => {
            let _ = writeln!(
                out,
                "@OptIn(ExperimentalSerializationApi::class)\n@Serializable\n@JsonClassDiscriminator(\"{tag}\")\nsealed interface {name} {{"
            );
            for v in &e.variants {
                kdoc(out, "  ", &docs(&v.attrs));
                let _ = writeln!(
                    out,
                    "  @Serializable\n  @SerialName(\"{}\")",
                    variant_name(v)
                );
                match &v.fields {
                    Fields::Unit => {
                        let _ = writeln!(out, "  data object {} : {name}\n", v.ident);
                    }
                    Fields::Named(fields) => {
                        let _ = writeln!(out, "  data class {}(", v.ident);
                        // serde's rename_all on an enum names the variants; the fields inside keep their own names.
                        parameters(out, "    ", fields, false)
                            .map_err(|err| format!("{name}::{}: {err}", v.ident))?;
                        let _ = writeln!(out, "  ) : {name}\n");
                    }
                    Fields::Unnamed(_) => {
                        return Err(format!(
                            "{name}::{}: tuple variants are not supported",
                            v.ident
                        ));
                    }
                }
            }
            let _ = writeln!(out, "}}\n");
        }
    }
    Ok(())
}

/// The Kotlin for the exported DTOs of `sources` (each a Rust file's text), in file order.
pub fn generate(sources: &[&str]) -> Result<String, String> {
    let mut out = String::from(
        "// Generated by `cargo xtask kotlin-dtos` from the engine's Rust DTOs (crates/runtime). Do not edit: change the\n\
         // Rust and run it again (a test fails while this file is out of date).\n\n\
         @file:Suppress(\"unused\")\n\n\
         package dev.pyxee.engine\n\n\
         import kotlinx.serialization.ExperimentalSerializationApi\n\
         import kotlinx.serialization.SerialName\n\
         import kotlinx.serialization.Serializable\n\
         import kotlinx.serialization.json.JsonClassDiscriminator\n\n",
    );
    for source in sources {
        let file = syn::parse_file(source).map_err(|e| e.to_string())?;
        for item in &file.items {
            match item {
                Item::Struct(s) if exported(&s.attrs) => item_struct(&mut out, s)?,
                Item::Enum(e) if exported(&e.attrs) => item_enum(&mut out, e)?,
                _ => {}
            }
        }
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    Ok(out)
}

/// Reads [`SOURCES`] under `root` and returns the Kotlin.
pub fn generate_from(root: &std::path::Path) -> Result<String, String> {
    let texts = SOURCES
        .iter()
        .map(|s| std::fs::read_to_string(root.join(s)).map_err(|e| format!("{s}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    generate(&texts.iter().map(String::as_str).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structs_get_camel_case_fields_and_optional_ones_default_to_null() {
        let k = generate(&[r#"
            /// A song.
            #[derive(Serialize, Deserialize, TS)]
            #[serde(rename_all = "camelCase")]
            #[ts(export)]
            pub struct TrackDto {
                pub key: String,
                /// Milliseconds.
                #[ts(type = "number | null")]
                pub duration_ms: Option<u64>,
                pub bins: Vec<u8>,
                pub lufs: f64,
            }
            pub struct NotExported { pub x: u8 }
        "#])
        .unwrap();
        assert!(
            k.contains(
                "/**\n * A song.\n */\n@Serializable\ndata class TrackDto(\n  val key: String,\n"
            ),
            "{k}"
        );
        assert!(k.contains("  val durationMs: Long? = null,\n"), "{k}");
        assert!(
            k.contains("  val bins: List<Int>,\n  val lufs: Double,\n)"),
            "{k}"
        );
        assert!(!k.contains("NotExported"));
    }

    #[test]
    fn tagged_enums_rename_variants_but_not_their_fields() {
        let k = generate(&[r#"
            #[serde(tag = "type", rename_all = "camelCase")]
            #[ts(export)]
            pub enum CommandDto { Toggle, MoveUpcoming { entry_id: u64, to: usize } }
        "#])
        .unwrap();
        assert!(
            k.contains("@JsonClassDiscriminator(\"type\")\nsealed interface CommandDto {"),
            "{k}"
        );
        assert!(
            k.contains("  @SerialName(\"toggle\")\n  data object Toggle : CommandDto"),
            "{k}"
        );
        assert!(
            k.contains("  @SerialName(\"moveUpcoming\")\n  data class MoveUpcoming(\n"),
            "{k}"
        );
        assert!(k.contains("    @SerialName(\"entry_id\") val entryId: Long,\n    val to: Long,\n  ) : CommandDto"), "{k}");
    }

    #[test]
    fn unit_enums_are_strings() {
        let k = generate(&[r#"
            #[serde(rename_all = "camelCase")]
            #[ts(export)]
            pub enum RepeatDto { Off, All, RateLimited }
        "#])
        .unwrap();
        assert!(k.contains("enum class RepeatDto {\n  @SerialName(\"off\") Off,\n  @SerialName(\"all\") All,\n  @SerialName(\"rateLimited\") RateLimited,\n}"), "{k}");
    }

    #[test]
    fn shapes_it_cannot_write_correctly_are_refused_by_name() {
        let untagged = r"#[ts(export)] pub enum Bad { A(u8) }";
        assert!(generate(&[untagged]).unwrap_err().contains("Bad"));
        let other =
            r#"#[serde(rename_all = "snake_case")] #[ts(export)] pub struct S { pub a: u8 }"#;
        assert!(generate(&[other]).unwrap_err().contains("S:"));
        let map = r"#[ts(export)] pub struct M { pub a: HashMap<String, u8> }";
        assert!(generate(&[map]).unwrap_err().contains("M:"));
    }

    #[test]
    fn keywords_are_escaped() {
        assert_eq!(ident("in"), "`in`");
        assert_eq!(ident("type"), "type");
        assert_eq!(camel("position_ms"), "positionMs");
    }

    /// The Kotlin in the Android app is what the Rust DTOs give. Run `cargo xtask kotlin-dtos` when this fails.
    #[test]
    fn the_android_dtos_are_up_to_date() {
        let root = crate::workspace_root();
        let want = generate_from(&root).unwrap();
        let have = std::fs::read_to_string(root.join(OUTPUT))
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            have == want,
            "{OUTPUT} is out of date: run `cargo xtask kotlin-dtos`"
        );
    }
}
