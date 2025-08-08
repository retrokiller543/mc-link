//! Proc macros for mc-link configuration

use proc_macro::TokenStream;
use quote::{quote, format_ident};
use syn::{
    parse_macro_input, parse::{Parse, ParseStream}, 
    Attribute, Expr, Field, Fields, Ident, Token, Type, Visibility,
    Result as SynResult
};

/// Input structure for the config_struct function-like macro
struct ConfigStruct {
    attrs: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    fields: Vec<ConfigField>,
}

struct ConfigField {
    attrs: Vec<Attribute>,
    vis: Visibility,
    name: Ident,
    ty: Type,
    default: Expr,
}

impl Parse for ConfigStruct {
    fn parse(input: ParseStream) -> SynResult<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis = input.parse()?;
        input.parse::<Token![struct]>()?;
        let name = input.parse()?;
        
        let content;
        syn::braced!(content in input);
        
        let mut fields = Vec::new();
        while !content.is_empty() {
            let field_attrs = content.call(Attribute::parse_outer)?;
            let field_vis = content.parse()?;
            let field_name = content.parse()?;
            content.parse::<Token![:]>()?;
            let field_type = content.parse()?;
            content.parse::<Token![=]>()?;
            let default_value = content.parse()?;
            content.parse::<Token![,]>()?;
            
            fields.push(ConfigField {
                attrs: field_attrs,
                vis: field_vis,
                name: field_name,
                ty: field_type,
                default: default_value,
            });
        }
        
        Ok(ConfigStruct {
            attrs,
            vis,
            name,
            fields,
        })
    }
}

/// Function-like proc macro for defining configuration structs with serde defaults.
///
/// Usage:
/// ```rust
/// config_struct! {
///     /// My config struct
///     pub struct MyConfig {
///         /// A number field
///         pub count: i32 = 42,
///         /// A string field
///         pub name: String = "default".to_string(),
///     }
/// }
/// ```
#[proc_macro]
pub fn config_struct(input: TokenStream) -> TokenStream {
    let config = parse_macro_input!(input as ConfigStruct);
    
    let struct_attrs = &config.attrs;
    let struct_vis = &config.vis;
    let struct_name = &config.name;
    
    // Generate default functions
    let default_functions: Vec<_> = config.fields.iter().map(|field| {
        let fn_name = format_ident!("default_{}", field.name);
        let field_type = &field.ty;
        let default_expr = &field.default;
        
        quote! {
            fn #fn_name() -> #field_type {
                #default_expr
            }
        }
    }).collect();
    
    // Generate struct fields with serde default attributes
    let struct_fields: Vec<_> = config.fields.iter().map(|field| {
        let field_attrs = &field.attrs;
        let field_vis = &field.vis;
        let field_name = &field.name;
        let field_type = &field.ty;
        let default_fn_name = format!("{}::default_{}", struct_name, field.name);
        
        quote! {
            #(#field_attrs)*
            #[serde(default = #default_fn_name)]
            #field_vis #field_name: #field_type
        }
    }).collect();
    
    // Generate Default implementation
    let default_fields: Vec<_> = config.fields.iter().map(|field| {
        let field_name = &field.name;
        let default_expr = &field.default;
        
        quote! {
            #field_name: #default_expr
        }
    }).collect();
    
    // Generate From<T> for config::Value implementation
    let from_fields: Vec<_> = config.fields.iter().map(|field| {
        let field_name = &field.name;
        let field_name_str = field.name.to_string();
        
        quote! {
            (#field_name_str.to_string(), val.#field_name.into())
        }
    }).collect();
    
    let output = quote! {
        #(#struct_attrs)*
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        #struct_vis struct #struct_name {
            #(#struct_fields,)*
        }
        
        impl #struct_name {
            #(#default_functions)*
        }
        
        impl Default for #struct_name {
            fn default() -> Self {
                Self {
                    #(#default_fields,)*
                }
            }
        }
        
        impl From<#struct_name> for config::Value {
            fn from(val: #struct_name) -> Self {
                use config::{ValueKind, Map};

                Self::new(
                    None,
                    ValueKind::Table(Map::from_iter(vec![
                        #(#from_fields,)*
                    ])),
                )
            }
        }
    };
    
    output.into()
}
