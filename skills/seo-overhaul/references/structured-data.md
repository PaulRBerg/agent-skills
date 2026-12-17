# Structured Data

Use this reference for audit layer 4. Google's documentation supported these facts on 2026-12-14. Google retires rich
result types often. Check the
[search gallery](https://developers.google.com/search/docs/appearance/structured-data/search-gallery) before you add a
type for a rich result.

## Contents

- [Rules](#rules)
- [Name the consumer](#name-the-consumer)
- [Supported types](#supported-types)
- [Retired types](#retired-types)
- [Node guidance](#node-guidance)
- [Example graphs](#example-graphs)
- [Validation](#validation)

## Rules

- Write JSON-LD in a `<script type="application/ld+json">` element in the server HTML.
- Describe only content that is visible on the same page.
- For a live audit, compare each value with visible page content. For implementation, use data from the repository or
  the owner. When a required value does not exist, record an `owner` finding. Do not invent the value.
- Add review and rating markup only for real reviews that the page shows. Google does not accept reviews that a business
  publishes about itself for `Organization` or `LocalBusiness`.
- Build one connected graph for each page. Give each node a stable `@id` and refer to shared nodes by that `@id`.
- Define the site-wide nodes once in the site identity module. Each template adds its own page nodes.
- Serialize the graph with a JSON serializer. Before you embed the JSON in HTML, replace each `<` with `\u003c`.
- Use the most specific type that is true. Do not add a type because a template makes it easy.
- Read the required properties in Google's page for the type before you add it.

## Name the Consumer

Before you add markup, name what reads it:

| Consumer                           | What it uses                                                                     |
| ---------------------------------- | -------------------------------------------------------------------------------- |
| Google rich results                | Only the types in the search gallery, with their required properties.            |
| Google site name, logo, and panels | `WebSite` and `Organization` on the home page.                                   |
| Other engines and tools            | schema.org types in general. Their use is mostly undocumented.                   |
| AI features                        | Google states that AI features need no special markup. Promise no citation gain. |

## Supported Types

These types produced a Google rich result or a documented feature at the last check.

| Type                                        | Template that fits                                                  |
| ------------------------------------------- | ------------------------------------------------------------------- |
| `Organization`                              | Home page or one about page: logo, contact, profiles.               |
| `WebSite`                                   | Home page: the site name.                                           |
| `Article`, `NewsArticle`, `BlogPosting`     | Articles, posts, and news.                                          |
| `BreadcrumbList`                            | Any page below the home page. Google shows it on desktop only.      |
| `ProfilePage`                               | Author, team member, and about-me pages.                            |
| `Product` with `Offer`                      | Product pages with a real price and availability.                   |
| `Review`, `AggregateRating`                 | Pages that show real reviews of a product, recipe, or similar item. |
| `LocalBusiness`                             | A business with a physical location or service area.                |
| `SoftwareApplication`                       | An application page with real pricing and rating data.              |
| `Event`, `JobPosting`, `Recipe`, `Movie`    | Pages whose main entity is that item.                               |
| `VideoObject`                               | Pages where a video is the main content.                            |
| `QAPage`, `DiscussionForumPosting`          | Pages where users post questions, answers, or discussion.           |
| `Course` lists, `Dataset`, vacation rentals | Sites of that kind. `Dataset` appears only in Dataset Search.       |
| Paywalled content (`isAccessibleForFree`)   | Pages behind a subscription.                                        |

## Retired Types

Do not add these types to get a rich result. Markup that already exists and is accurate does no harm. Leave it. Remove
it only when it is inaccurate.

| Type                                                                                 | State                                                     |
| ------------------------------------------------------------------------------------ | --------------------------------------------------------- |
| `FAQPage`                                                                            | Restricted in August 2023. Not shown since 2026-05-07.    |
| `HowTo`                                                                              | Removed in 2023.                                          |
| Sitelinks search box (`SearchAction` on `WebSite`)                                   | Removed in November 2024.                                 |
| Course info, estimated salary, learning video, special announcement, vehicle listing | Phased out from June 2025.                                |
| `ClaimReview`                                                                        | Phased out of Search. Fact Check Explorer still reads it. |
| Practice problem                                                                     | Deprecated in November 2025.                              |

A visible question-and-answer section remains useful content. It needs no `FAQPage` markup.

## Node Guidance

### Organization

Source: [Organization](https://developers.google.com/search/docs/appearance/structured-data/organization).

- Place it on the home page or on one about page. Google requires no property.
- Useful properties: `name`, `alternateName`, `url`, `logo`, `sameAs`, `contactPoint`, `address`, `telephone`, `email`,
  and `legalName`.
- The `logo` must be at least 112×112 pixels and readable on a white background.
- `sameAs` lists the organization's real profiles on other sites.
- Use `Person` in place of `Organization` for a personal site.

### WebSite

Place it on the home page with `name` and `url`. `alternateName` is optional. Match the name that the pages show.

### Article

Source: [Article](https://developers.google.com/search/docs/appearance/structured-data/article).

- Google requires no property. It recommends `headline`, `image`, `datePublished`, `dateModified`, and `author`.
- Use ISO 8601 dates with a time zone offset. `dateModified` changes only when the content changes.
- Give each author one entry of the correct type. Put only the name in `author.name`. Put a job title in `jobTitle`.
- Point `author.url` at a page that identifies the author, such as a `ProfilePage`.
- Show the same byline and dates in the visible page.

### ProfilePage

Set `mainEntity` to a `Person` or an `Organization` with a `name`. Add `sameAs` for the entity's real profiles.

### BreadcrumbList

List the path from the home page to the current page. Each `ListItem` has a `position`, a `name`, and an `item` URL. The
visible breadcrumb must match.

### Product

Add `Product` only on a page that sells or describes one product. Take `price`, `priceCurrency`, and `availability` from
the same data that renders the page. A stale price is worse than no markup.

## Example Graphs

Home page:

```json
{
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "Organization",
      "@id": "https://example.com/#organization",
      "name": "Example",
      "url": "https://example.com/",
      "logo": "https://example.com/logo.png",
      "sameAs": ["https://github.com/example"]
    },
    {
      "@type": "WebSite",
      "@id": "https://example.com/#website",
      "name": "Example",
      "url": "https://example.com/",
      "publisher": { "@id": "https://example.com/#organization" }
    }
  ]
}
```

Article page:

```json
{
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "BlogPosting",
      "@id": "https://example.com/blog/post#article",
      "headline": "The visible headline",
      "image": ["https://example.com/blog/post/cover.png"],
      "datePublished": "2026-03-02T09:00:00+00:00",
      "dateModified": "2026-06-18T14:30:00+00:00",
      "author": { "@type": "Person", "name": "A. Author", "url": "https://example.com/authors/a-author" },
      "publisher": { "@id": "https://example.com/#organization" },
      "mainEntityOfPage": "https://example.com/blog/post"
    },
    {
      "@type": "BreadcrumbList",
      "itemListElement": [
        { "@type": "ListItem", "position": 1, "name": "Blog", "item": "https://example.com/blog" },
        { "@type": "ListItem", "position": 2, "name": "The visible headline", "item": "https://example.com/blog/post" }
      ]
    }
  ]
}
```

## Validation

1. Parse every block. The probe reports parse failures and the types that it found.
2. Compare each property with the visible page. Remove a property that the page does not show.
3. Confirm that each `@id` reference resolves to a node on the page or on the home page.
4. For a public page, the [Rich Results Test](https://search.google.com/test/rich-results) and the
   [Schema Markup Validator](https://validator.schema.org/) give an external check. Both send the URL or the code to an
   external service. Use them only for public content.

The probe reads the HTML before JavaScript runs. When a framework injects JSON-LD in the browser, move it to the server
HTML.
