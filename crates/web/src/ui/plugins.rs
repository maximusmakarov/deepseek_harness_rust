//! Plugin catalogue views: the package card used by the Discover tab.

use leptos::prelude::*;

use crate::ui::api::PackageHit;
use crate::ui::icons::Icon;

#[component]
pub(crate) fn PackageCard(
    package: PackageHit,
    average: f64,
    count: usize,
    on_install: Callback<String>,
    on_info: Callback<String>,
    on_review: Callback<String>,
) -> impl IntoView {
    let name = package.name.clone();
    let install_name = name.clone();
    let info_name = name.clone();
    let review_name = name.clone();
    let category = package.category.clone();
    view! {
        <article class="plugin-card">
            <div class="plugin-card-head">
                <div class="plugin-art"><Icon name="plugins" /></div>
                <div class="plugin-card-copy">
                    <h4>{package.name.clone()}</h4>
                    <p>{package.description.clone()}</p>
                </div>
            </div>
            <div class="plugin-card-meta">
                {(!category.is_empty()).then(|| view! { <span class="plugin-tag">{category}</span> })}
                <span class="plugin-rating">{format!("★ {average:.1} ({count})")}</span>
            </div>
            <div class="plugin-card-actions">
                <button class="primary" on:click=move |_| on_install.run(install_name.clone())>"Install"</button>
                <button on:click=move |_| on_info.run(info_name.clone())>"Info"</button>
                <button on:click=move |_| on_review.run(review_name.clone())>"Review"</button>
            </div>
        </article>
    }
}
