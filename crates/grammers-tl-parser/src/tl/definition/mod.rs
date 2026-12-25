// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::fmt;
use std::str::FromStr;

use crate::errors::{ParamParseError, ParseError};
use crate::tl::parameter_type::NormalParameterType;
use crate::tl::{Category, Flag, Parameter, ParameterType, Type};
use crate::utils::infer_id;

/// A [Type Language] definition.
///
/// [Type Language]: https://core.telegram.org/mtproto/TL
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    /// The full name of this definition.
    full_name: String,

    /// Optimization to quickly query the name part from the full name.
    name_start_idx: usize,

    /// The numeric identifier of this definition.
    ///
    /// If a definition has an identifier, it overrides this value.
    /// Otherwise, the identifier is inferred from the definition.
    pub id: u32,

    /// A possibly-empty list of parameters this definition has.
    pub params: Vec<Parameter>,

    /// The type to which this definition belongs to.
    pub ty: Type,

    /// The category to which this definition belongs to.
    pub category: Category,
}

impl fmt::Display for Definition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{:x}", self.full_name, self.id)?;

        // If any parameter references a generic, make sure to define it early
        let mut type_defs = vec![];
        for param in self.params.iter() {
            if let ParameterType::Normal(NormalParameterType { ty, .. }) = &param.ty {
                ty.find_generic_refs(&mut type_defs);
            }
        }
        type_defs.sort_unstable();
        type_defs.dedup();
        for type_def in type_defs {
            write!(f, " {{{type_def}:Type}}")?;
        }

        for param in self.params.iter() {
            write!(f, " {param}")?;
        }
        write!(f, " = {}", self.ty)?;
        Ok(())
    }
}

impl FromStr for Definition {
    type Err = ParseError;

    /// Parses a [Type Language] definition.
    ///
    /// # Examples
    ///
    /// ```
    /// use grammers_tl_parser::tl::Definition;
    ///
    /// assert!("sendMessage chat_id:int message:string = Message".parse::<Definition>().is_ok());
    /// ```
    ///
    /// [Type Language]: https://core.telegram.org/mtproto/TL
    fn from_str(definition: &str) -> Result<Self, Self::Err> {
        if definition.trim().is_empty() {
            return Err(ParseError::Empty);
        }

        // Parse `(left = ty)`
        let (left, ty) = match definition.split_once('=') {
            Some((ls, t)) => (ls.trim(), t.trim()),
            None => return Err(ParseError::MissingType),
        };

        let mut ty = Type::from_str(ty).map_err(|_| ParseError::MissingType)?;

        // Parse `name middle`
        let (name, middle) = match left.split_once(|c: char| c.is_whitespace()) {
            Some((name, middle)) => (name.trim_end(), middle.trim_start()),
            None => (left, ""),
        };

        // Parse `name#id`
        let (name, id) = match name.split_once('#') {
            Some((name, id)) => (name.trim_end(), Some(id.trim_start())),
            None => (name, None),
        };

        // Parse `ns1.ns2.name`
        if name.split('.').any(|part| part.is_empty()) {
            return Err(ParseError::MissingName);
        }
        let name_start_idx = name.rfind('.').map(|i| i + 1).unwrap_or_default();

        // Parse `id`
        let id = match id {
            Some(id) => u32::from_str_radix(id, 16).map_err(ParseError::InvalidId)?,
            None => infer_id(definition),
        };

        // Parse `middle`
        let mut type_defs = vec![];
        let mut flag_defs = vec![];

        let params = middle
            .split_whitespace()
            .map(Parameter::from_str)
            .filter_map(|p| match p {
                // If the parameter is a type definition save it
                // and ignore this parameter.
                Err(ParamParseError::TypeDef { name }) => {
                    type_defs.push(name);
                    None
                }

                Ok(p) => match p {
                    // If the parameter is a flag definition save both
                    // the definition and the parameter.
                    Parameter {
                        ref name,
                        ty: ParameterType::Flags,
                    } => {
                        flag_defs.push(name.clone());
                        Some(Ok(p))
                    }

                    // If the parameter type is a generic ref ensure it's valid.
                    Parameter {
                        ty:
                            ParameterType::Normal(NormalParameterType {
                                ty:
                                    Type {
                                        ref full_name,
                                        generic_ref: true,
                                        ..
                                    },
                                ..
                            }),
                        ..
                    } if !type_defs.contains(full_name) => {
                        Some(Err(ParseError::InvalidParam(ParamParseError::MissingDef)))
                    }

                    // If the parameter type references a flag ensure it's valid
                    Parameter {
                        ty:
                            ParameterType::Normal(NormalParameterType {
                                flag: Some(Flag { ref name, .. }),
                                ..
                            }),
                        ..
                    } if !flag_defs.contains(name) => {
                        Some(Err(ParseError::InvalidParam(ParamParseError::MissingDef)))
                    }

                    // Any other parameter that's okay should just be passed as-is.
                    p => Some(Ok(p)),
                },

                // Unimplenented parameters are unimplemented definitions.
                Err(ParamParseError::NotImplemented) => Some(Err(ParseError::NotImplemented)),

                // Any error should just become a `ParseError`
                Err(x) => Some(Err(ParseError::InvalidParam(x))),
            })
            .collect::<Result<_, ParseError>>()?;

        // The type lacks `!` so we determine if it's a generic one based
        // on whether its name is known in a previous parameter type def.
        if type_defs.contains(&ty.full_name) {
            ty.generic_ref = true;
        }

        Ok(Definition {
            full_name: name.to_owned(),
            name_start_idx,
            id,
            params,
            ty,
            category: Category::Types,
        })
    }
}

impl Definition {
    /// The dot-separated namespace string, if any.
    ///
    /// To date, no Telegram definitions contain a nested namespace.
    pub fn namespace(&self) -> Option<&str> {
        self.name_start_idx
            .checked_sub(1)
            .map(|i| &self.full_name[..i])
    }

    // The name of this definition. Also known as "predicate" or "method".
    pub fn name(&self) -> &str {
        &self.full_name[self.name_start_idx..]
    }

    /// The full name of this definition,
    /// with namespace and name joined by a dot.
    pub fn full_name(&self) -> &str {
        &self.full_name
    }
}

#[cfg(test)]
mod tests;
