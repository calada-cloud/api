use proc_macro::TokenStream;
use quote::quote;
use syn::{
    Ident, ItemFn, ItemStruct, Token,
    parse::{Parse, ParseStream},
    parse_macro_input,
    punctuated::Punctuated,
};

/// Registers a repository for a `(domain, backend)` pair, so `#[transactional]`
/// can build it from a transaction.
///
/// ```ignore
/// #[repository(domain = Project, backend = Postgres)]
/// pub struct PgProjectRepository<'tx> { tx: SharedTx<'tx> }
/// ```
#[proc_macro_attribute]
pub fn repository(args: TokenStream, input: TokenStream) -> TokenStream {
    let RepositoryAttrs { domain, backend } = parse_macro_input!(args as RepositoryAttrs);
    let item = parse_macro_input!(input as ItemStruct);
    let name = &item.ident;

    quote! {
        #item

        impl crate::infrastructure::registry::RepoFor<
            crate::infrastructure::registry::domain::#domain
        > for crate::infrastructure::registry::backend::#backend {
            type Repo<'tx> = #name<'tx>;

            fn build<'tx>(
                tx: &crate::infrastructure::postgres::SharedTx<'tx>,
            ) -> Self::Repo<'tx> {
                #name { tx: tx.clone() }
            }
        }
    }
    .into()
}

/// Runs the method body in one transaction and binds `<name>_repository` for
/// each listed domain. Commits on `Ok`, rolls back on `Err`.
///
/// ```ignore
/// #[transactional(project)]
/// pub async fn list_projects(&self, caller: &Caller) -> Result<Vec<Project>, CoreError> {
///     project_repository.list(caller).await
/// }
/// ```
#[proc_macro_attribute]
pub fn transactional(args: TokenStream, input: TokenStream) -> TokenStream {
    let domains = parse_macro_input!(args with Punctuated::<Ident, Token![,]>::parse_terminated);
    let ItemFn {
        attrs,
        vis,
        sig,
        block,
    } = parse_macro_input!(input as ItemFn);

    let bindings = domains.iter().map(|name| {
        let binding = Ident::new(&format!("{name}_repository"), name.span());
        let domain = Ident::new(&pascal_case(&name.to_string()), name.span());
        quote! {
            let mut #binding = <
                crate::infrastructure::registry::Backend
                as crate::infrastructure::registry::RepoFor<
                    crate::infrastructure::registry::domain::#domain
                >
            >::build(&tx);
        }
    });
    let statements = &block.stmts;

    quote! {
        #(#attrs)*
        #vis #sig {
            crate::infrastructure::postgres::with_tx(&self.pool, async |tx| {
                #(#[allow(unused_mut)] #bindings)*
                #(#statements)*
            })
            .await
        }
    }
    .into()
}

struct RepositoryAttrs {
    domain: Ident,
    backend: Ident,
}

impl Parse for RepositoryAttrs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut domain = None;
        let mut backend = None;
        for KeyValue { key, value } in Punctuated::<KeyValue, Token![,]>::parse_terminated(input)? {
            match key.to_string().as_str() {
                "domain" => domain = Some(value),
                "backend" => backend = Some(value),
                other => {
                    let message = format!("unknown key `{other}`, expected `domain` or `backend`");
                    return Err(syn::Error::new(key.span(), message));
                }
            }
        }
        Ok(Self {
            domain: domain.ok_or_else(|| input.error("missing `domain`"))?,
            backend: backend.ok_or_else(|| input.error("missing `backend`"))?,
        })
    }
}

struct KeyValue {
    key: Ident,
    value: Ident,
}

impl Parse for KeyValue {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let key = input.parse()?;
        input.parse::<Token![=]>()?;
        let value = input.parse()?;
        Ok(Self { key, value })
    }
}

fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect()
}
