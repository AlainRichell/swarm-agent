"""HTML views for the SWARM demo shop."""

from __future__ import annotations

from html import escape

ICON_LAMP = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<path d="M25 39V24"/><path d="M12 24h26l-7-14H19z"/><path d="M14 39h22"/></svg>'
)
ICON_DESK = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<rect x="6" y="14" width="36" height="24" rx="4"/><path d="M18 14v24M30 14v24"/>'
    '<path d="M6 26h36"/><path d="M22 20h4M34 20h2"/></svg>'
)
ICON_BOOK = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<rect x="12" y="7" width="24" height="34" rx="3"/><path d="M17 7v34"/>'
    '<path d="M22 16h9M22 22h9M22 28h5"/></svg>'
)
ICON_ROLL = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<rect x="6" y="15" width="36" height="18" rx="9"/><path d="M16 15v18M24 15v18M32 15v18"/>'
    '<circle cx="12" cy="24" r="2"/></svg>'
)
ICON_MUG = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<path d="M9 16h22v15a7 7 0 0 1-7 7h-8a7 7 0 0 1-7-7z"/>'
    '<path d="M31 20h4a5 5 0 0 1 0 10h-4"/><path d="M15 9v3M23 6v3"/></svg>'
)
ICON_METER = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<rect x="13" y="6" width="22" height="36" rx="4"/><circle cx="24" cy="25" r="6"/>'
    '<path d="M24 19v6M18 12h12M21 36h6"/></svg>'
)
ICON_DEFAULT = (
    '<svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.2" '
    'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
    '<path d="M24 7l14 8v18l-14 8-14-8V15z"/><path d="M10 15l14 8 14-8M24 23v18"/></svg>'
)
ICONS = {
    "Desk": ICON_DESK,
    "Lighting": ICON_LAMP,
    "Paper": ICON_BOOK,
    "Workshop": ICON_ROLL,
    "Kitchen": ICON_MUG,
    "Tools": ICON_METER,
}


def money(cents: int) -> str:
    return f"${int(cents) / 100:,.2f}"


def layout(title: str, body: str, active: str = "") -> str:
    catalog_class = "is-active" if active == "catalog" else ""
    admin_class = "is-active" if active == "admin" else ""
    return f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{escape(title)} · SWARM Supply</title>
  <link rel="stylesheet" href="/static/style.css">
</head>
<body>
  <header class="site-header">
    <a class="brand" href="/" aria-label="SWARM Supply home">
      <span class="brand-mark" aria-hidden="true">S</span>
      <span class="brand-name">SWARM Supply</span>
    </a>
    <nav class="site-nav" aria-label="Main navigation">
      <a href="/" class="{catalog_class}">Catalog</a>
      <a href="/admin" class="admin-link {admin_class}">Admin <span aria-hidden="true">→</span></a>
    </nav>
  </header>
  {body}
  <footer class="site-footer">
    <span>SWARM demo shop</span>
    <span>Local SQLite · no external services</span>
  </footer>
</body>
</html>
"""


def products_page(products) -> str:
    cards = []
    for index, product in enumerate(products):
        stock = int(product["stock"])
        stock_class = "stock-out" if stock == 0 else ("stock-low" if stock <= 8 else "stock-ok")
        stock_text = "Out of stock" if stock == 0 else f"{stock} in stock"
        icon = ICONS.get(product["category"], ICON_DEFAULT)
        cards.append(
            f"""
        <article class="product-card">
          <div class="product-art art-{(index % 6) + 1}">
            <span class="art-cat">{escape(product['category'])}</span>
            <span class="art-no">{index + 1:02d}</span>
            <span class="art-icon">{icon}</span>
          </div>
          <div class="product-body">
            <h3>{escape(product['name'])}</h3>
            <p>{escape(product['description'])}</p>
            <div class="product-meta">
              <span class="price">{money(product['price_cents'])}</span>
              <span class="stock {stock_class}">{stock_text}</span>
            </div>
          </div>
        </article>"""
        )
    body = f"""
  <main class="page">
    <section class="hero">
      <p class="eyebrow">SWARM demo catalog</p>
      <h1>Workbench essentials,<br>without the noise.</h1>
      <p class="lede">Six seeded products served from SQLite. Sign in as admin to add or remove stock.</p>
    </section>
    <section class="catalog" aria-labelledby="catalog-title">
      <div class="section-head">
        <h2 id="catalog-title">Products</h2>
        <span class="pill">{len(products)} in catalog</span>
      </div>
      <div class="product-grid">{''.join(cards)}
      </div>
    </section>
  </main>"""
    return layout("Catalog", body, active="catalog")


def login_page(error: str | None = None, username: str = "") -> str:
    error_html = f'<p class="form-error" role="alert">{escape(error)}</p>' if error else ""
    body = f"""
  <main class="auth-page">
    <section class="auth-card">
      <p class="eyebrow">Admin area</p>
      <h1>Sign in</h1>
      <p class="auth-lede">Manage the product catalog for this demo shop.</p>
      {error_html}
      <form class="auth-form" method="post" action="/admin/login">
        <label for="username">Username</label>
        <input id="username" name="username" type="text" autocomplete="username" autocapitalize="none"
               spellcheck="false" value="{escape(username)}" required autofocus>
        <label for="password">Password</label>
        <input id="password" name="password" type="password" autocomplete="current-password" required>
        <button id="login-submit" class="btn btn-primary btn-block" type="submit">Sign in</button>
      </form>
      <p class="demo-creds">Demo credentials <code>admin</code> / <code>swarm-demo</code></p>
    </section>
  </main>"""
    return layout("Sign in", body)


def admin_page(admin: str, products, error: str | None = None, form: dict | None = None) -> str:
    form = form or {}
    products = list(products)
    total_units = sum(int(product["stock"]) for product in products)
    total_value = sum(int(product["price_cents"]) * int(product["stock"]) for product in products)
    rows = []
    for product in products:
        rows.append(
            f"""
          <tr>
            <td class="td-name"><strong>{escape(product['name'])}</strong><span>{escape(product['description'])}</span></td>
            <td>{escape(product['category'])}</td>
            <td class="num">{money(product['price_cents'])}</td>
            <td class="num">{int(product['stock'])}</td>
            <td class="td-actions">
              <form method="post" action="/admin/products/{int(product['id'])}/delete"
                    onsubmit="return confirm('Remove this product?')">
                <button class="btn-link danger" type="submit">Remove</button>
              </form>
            </td>
          </tr>"""
        )
    if not rows:
        rows.append('<tr><td class="empty" colspan="5">No products yet. Add the first one above.</td></tr>')
    error_html = f'<p class="form-error" role="alert">{escape(error)}</p>' if error else ""
    body = f"""
  <main class="page admin-page">
    <div class="admin-top">
      <div>
        <p class="eyebrow">Admin</p>
        <h1>Products</h1>
      </div>
      <div class="admin-actions">
        <span id="admin-session" class="pill pill-strong">Signed in as {escape(admin)}</span>
        <form method="post" action="/admin/logout">
          <button class="btn btn-ghost" type="submit">Sign out</button>
        </form>
      </div>
    </div>

    <div id="admin-panel" class="admin-panel">
      {error_html}
      <section class="stat-grid" aria-label="Inventory summary">
        <div class="stat-card"><span>Products</span><strong>{len(products)}</strong></div>
        <div class="stat-card"><span>Units in stock</span><strong>{total_units}</strong></div>
        <div class="stat-card"><span>Inventory value</span><strong>{money(total_value)}</strong></div>
      </section>

      <section class="panel-card">
        <div class="panel-head">
          <h2>Add a product</h2>
          <p>Stored in SQLite and shown in the catalog immediately.</p>
        </div>
        <form class="add-form" method="post" action="/admin/products/add">
          <div class="field field-wide">
            <label for="name">Name</label>
            <input id="name" name="name" maxlength="80" required value="{escape(form.get('name', ''))}">
          </div>
          <div class="field">
            <label for="category">Category</label>
            <input id="category" name="category" maxlength="40" required value="{escape(form.get('category', ''))}">
          </div>
          <div class="field">
            <label for="price">Price (USD)</label>
            <input id="price" name="price" inputmode="decimal" placeholder="24.90" required
                   value="{escape(form.get('price', ''))}">
          </div>
          <div class="field">
            <label for="stock">Stock</label>
            <input id="stock" name="stock" type="number" min="0" max="100000" step="1" placeholder="0" required
                   value="{escape(form.get('stock', ''))}">
          </div>
          <div class="field field-wide">
            <label for="description">Description</label>
            <input id="description" name="description" maxlength="200" required
                   value="{escape(form.get('description', ''))}">
          </div>
          <div class="form-actions">
            <button class="btn btn-primary" type="submit">Add product</button>
          </div>
        </form>
      </section>

      <section class="panel-card">
        <div class="panel-head">
          <h2>Current stock</h2>
          <p>{len(products)} product(s) in the catalog.</p>
        </div>
        <div class="table-wrap">
          <table class="stock-table">
            <thead>
              <tr><th>Product</th><th>Category</th><th class="num">Price</th><th class="num">Stock</th><th></th></tr>
            </thead>
            <tbody>{''.join(rows)}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </main>"""
    return layout("Admin", body, active="admin")


def not_found_page() -> str:
    body = """
  <main class="page">
    <section class="hero">
      <p class="eyebrow">404</p>
      <h1>Nothing on this shelf.</h1>
      <p class="lede">The page you asked for does not exist. <a href="/">Back to the catalog</a>.</p>
    </section>
  </main>"""
    return layout("Not found", body)
