use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Fields, Ident, Lit};

#[proc_macro_derive(EnumBytes)]
pub fn enum_bytes(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let enum_name = &input.ident;

    let variants = match input.data {
        Data::Enum(data) => data.variants,
        _ => panic!("EnumBytes only works for enums, you dummy"),
    };

    if variants.len() > 255 {
        panic!("You have a shit ton of enum variants, you're probably doing something stupid.");
    }

    let mut enum_value: i32 = -1;

    let mappings = variants.iter().map(|variant| {
        let name = &variant.ident;

        match &variant.discriminant {
            Some((_, expr)) => match expr {
                syn::Expr::Lit(lit) => match &lit.lit {
                    Lit::Int(int) => {
                        if let Ok(value) = int.base10_parse::<u8>() {
                            enum_value = value as i32;
                        } else {
                            panic!("Unable to parse int value")
                        }
                    }
                    _ => panic!("invalid enum value"),
                },
                _ => panic!("invalid enum value"),
            },
            None => {
                enum_value += 1;
            }
        }

        let val = enum_value as u8;

        quote! {
            #val => #enum_name::#name,
        }
        //
    });

    TokenStream::from(quote! {
        impl NetworkedBytes for #enum_name {
            fn to_bytes(&self) -> Vec<u8> {
                vec![*self as u8]
            }

            fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
                let value = match *bytes.first()? {
                    #(#mappings)*
                    _ => return None,
                };
                Some((&bytes[1..], value))
            }
        }
    })
}

#[proc_macro_derive(Networked, attributes(delta))]
pub fn networked(input: TokenStream) -> TokenStream {
    // Parse the input tokens into a syntax tree
    let input = parse_macro_input!(input as DeriveInput);

    // Extract the name of the struct
    let struct_name = &input.ident;

    // Extract fields from the struct
    let fields = match input.data {
        Data::Struct(data_struct) => {
            if let Fields::Named(fields) = data_struct.fields {
                fields.named
            } else {
                panic!("OH SHit");
            }
        }
        _ => {
            return syn::Error::new_spanned(input, "Expected a struct with named fields")
                .to_compile_error()
                .into();
        }
    };

    // Iterate through the fields and collect identifiers and types
    let mut property_fields = Vec::new();
    let mut delta_flags = Vec::new();

    for field in fields {
        if let Some((field_ident, property_type)) = extract_property_info(&field) {
            delta_flags.push(field.attrs.iter().any(|a| a.path().is_ident("delta")));
            property_fields.push((field_ident, property_type));
        }
    }

    let delta_count = delta_flags.iter().filter(|d| **d).count();
    if delta_count > 2 {
        panic!("At most 2 delta properties are supported");
    }
    let header_group_count = ((property_fields.len() + 6) / 7).max(1);

    // Generate the new struct definition
    let properties_struct_name =
        Ident::new(&format!("{}Properties", struct_name), struct_name.span());
    let properties_fields = property_fields.iter().map(|(ident, ty)| {
        quote! {
            #[serde(skip_serializing_if = "Option::is_none")]
            #ident: Option<#ty>
        }
    });

    // Generate the implementation of Networked trait for the original struct
    let mut expanded = quote! {
        use serde::Serialize;
        use ts_rs::TS;
        use std::array::TryFromSliceError;

        #[derive(Serialize, Debug, TS, Eq, Clone, PartialEq)]
        #[ts(export)]
        pub struct #properties_struct_name {
            #(#properties_fields),*
        }
    };

    let dirty_checks = property_fields.iter().map(|(ident, _)| {
        quote! {
            if self.#ident.is_dirty() {
                return true;
            }
        }
    });

    let full_code = property_fields.iter().map(|(ident, _)| {
        quote! {
            #ident: self.#ident.get_full()
        }
    });

    let changed_code = property_fields.iter().map(|(ident, _)| {
        quote! {
            #ident: self.#ident.get_changed()
        }
    });

    // Implement default values for the properties
    let networked_impl = quote! {
        impl NetworkedEntity for #struct_name {
            fn get_full_properties(&self) -> EntityProperties {
                EntityProperties::#struct_name(#properties_struct_name {
                    #(#full_code),*
                })
            }

            fn get_changed_properties_and_reset(&mut self) -> EntityProperties {
                EntityProperties::#struct_name(#properties_struct_name {
                    #(#changed_code),*
                })
            }

            fn has_changes(&self) -> bool {
                #(#dirty_checks)*;
                return false;
            }
        }
    };

    expanded.extend(networked_impl);

    let mut delta_index = 0usize;
    let to_bytes = property_fields
        .iter()
        .zip(delta_flags.iter())
        .map(|((ident, _), is_delta)| {
            if *is_delta {
                let index = delta_index;
                delta_index += 1;
                quote! {
                    is_set.push(self.#ident.is_some());
                    if let Some(val) = &self.#ident {
                        crate::network::encoding::write_delta(*val, &mut base[#index], &mut bytes);
                    }
                }
            } else {
                quote! {
                    is_set.push(self.#ident.is_some());
                    if let Some(val) = &self.#ident {
                        bytes.extend(val.to_bytes());
                    }
                }
            }
        })
        .collect::<Vec<_>>();

    let property_init = property_fields.iter().map(|(ident, _)| {
        quote! {
            #ident: None
        }
    });

    let mut delta_index = 0usize;
    let property_loads = property_fields
        .iter()
        .zip(delta_flags.iter())
        .enumerate()
        .map(|(index, ((ident, ty), is_delta))| {
            if *is_delta {
                let base_index = delta_index;
                delta_index += 1;
                quote! {
                    if header[#index] {
                        let (rest, value) = crate::network::encoding::read_delta(data_bytes, &mut base[#base_index])?;
                        parsed.#ident = Some(value);
                        data_bytes = rest;
                    }
                }
            } else {
                quote! {
                    if header[#index] {
                        let data = #ty::from_bytes(data_bytes)?;
                        parsed.#ident = Some(data.1);
                        data_bytes = data.0;
                    }
                }
            }
        })
        .collect::<Vec<_>>();

    let property_impl = quote! {
        use crate::network::encoding::NetworkedBytes;
        use crate::network::encoding::property_header_bytes;
        use crate::network::encoding::parse_property_header_bytes;
        use crate::network::encoding::{DeltaBase, DeltaProperties};

        impl DeltaProperties for #properties_struct_name {
            const DELTA_FIELDS: usize = #delta_count;

            #[allow(unused_variables)]
            fn encode_with(&self, base: &mut DeltaBase) -> Vec<u8> {
                let mut bytes = vec![];
                let mut is_set = vec![];

                #(#to_bytes)*

                let mut header_bytes = property_header_bytes(is_set);
                header_bytes.extend(bytes);
                header_bytes
            }

            #[allow(unused_variables)]
            fn decode_with<'a>(bytes: &'a [u8], base: &mut DeltaBase) -> Option<(&'a [u8], Self)> {
                let (header, mut data_bytes) = parse_property_header_bytes(bytes, #header_group_count)?;

                let mut parsed = #properties_struct_name {
                    #(#property_init),*
                };

                #(#property_loads)*

                Some((data_bytes, parsed))
            }
        }

        impl NetworkedBytes for #properties_struct_name {
            fn to_bytes(&self) -> Vec<u8> {
                self.encode_with(&mut DeltaBase::default())
            }

            fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
                Self::decode_with(bytes, &mut DeltaBase::default())
            }
        }
    };

    expanded.extend(property_impl);

    // Return the generated implementation
    TokenStream::from(expanded)
}

// Helper function to extract the type inside Property<T>
fn extract_property_type(field: &syn::Field) -> Option<syn::Type> {
    let ty = &field.ty;
    if let syn::Type::Path(type_path) = ty {
        if let Some(segment) = type_path.path.segments.first() {
            if segment.ident == "Property" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(inner_type)) = args.args.first() {
                        return Some(inner_type.clone());
                    }
                }
            }
        }
    }
    None
}

fn extract_property_info(field: &syn::Field) -> Option<(syn::Ident, syn::Type)> {
    if let Some(ident) = &field.ident {
        if let Some(t) = extract_property_type(field) {
            return Some((ident.clone(), t));
        }
    }
    None
}

// Helper function to extract the identifier and type inside Property<T>
