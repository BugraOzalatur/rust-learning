//! `#[derive(RedactedDebug)]`: a `Debug` implementation that prints
//! `"<redacted>"` for fields marked `#[redact]`.
//!
//! Why a derive: `#[derive(Debug)]` on a struct holding a password or token
//! will happily print it into logs. Writing `Debug` by hand for every such
//! struct is tedious and easy to get wrong when fields are added later.
//!
//! Tests live in the `macros-examples` crate: a proc-macro crate can't use
//! its own macros in its unit tests.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Meta, parse_macro_input};

// ANCHOR: derive
/// Derives `Debug`, printing `<redacted>` for fields marked `#[redact]`.
///
/// Supported: structs with named fields, tuple structs and unit structs.
/// Enums and unions are rejected with a compile error that points at the type.
#[proc_macro_derive(RedactedDebug, attributes(redact))]
pub fn derive_redacted_debug(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let name_str = name.to_string();
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            name,
            "RedactedDebug supports only structs",
        ));
    };

    let body = match &data.fields {
        Fields::Named(fields) => {
            let entries = fields
                .named
                .iter()
                .map(|f| {
                    let ident = f.ident.as_ref().expect("named fields have identifiers");
                    let label = ident.to_string();
                    Ok(if is_redacted(&f.attrs)? {
                        quote! { .field(#label, &::core::format_args!("<redacted>")) }
                    } else {
                        quote! { .field(#label, &self.#ident) }
                    })
                })
                .collect::<syn::Result<Vec<_>>>()?;
            quote! { f.debug_struct(#name_str) #(#entries)* .finish() }
        }
        Fields::Unnamed(fields) => {
            let entries = fields
                .unnamed
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let index = syn::Index::from(i);
                    Ok(if is_redacted(&f.attrs)? {
                        quote! { .field(&::core::format_args!("<redacted>")) }
                    } else {
                        quote! { .field(&self.#index) }
                    })
                })
                .collect::<syn::Result<Vec<_>>>()?;
            quote! { f.debug_tuple(#name_str) #(#entries)* .finish() }
        }
        Fields::Unit => quote! { f.write_str(#name_str) },
    };

    // Generic structs work too: carry the impl generics and where clause over.
    // (Unlike `#[derive(Debug)]`, no `T: Debug` bounds are added automatically;
    // the compiler reports a missing bound at the field that needs it.)
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        // Absolute paths (`::core::...`) so the expansion works even if the user's
        // crate shadows `core` or `fmt`. This is macro hygiene for items.
        impl #impl_generics ::core::fmt::Debug for #name #ty_generics #where_clause {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                #body
            }
        }
    })
}

/// `#[redact]` → true. `#[redact(...)]` or `#[redact = ...]` → a spanned compile error.
fn is_redacted(attrs: &[syn::Attribute]) -> syn::Result<bool> {
    let mut found = false;
    for attr in attrs.iter().filter(|a| a.path().is_ident("redact")) {
        match &attr.meta {
            Meta::Path(_) => found = true,
            other => {
                return Err(syn::Error::new_spanned(
                    other,
                    "expected `#[redact]` without arguments",
                ));
            }
        }
    }
    Ok(found)
}
// ANCHOR_END: derive
