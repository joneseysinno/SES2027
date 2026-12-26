# 0228 A submittal is made from the calculations

Status: Accepted 2026-12-26 (aj: "lets build this with the recommendations",
step 7 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Follows
[ADR 0227](0227-calculations-name-the-pages-they-use.md).

Context: a contractor or a plan reviewer asks for the makers' data of the
products on a project. Someone looks up each hanger in a 388-page catalog,
prints its page, and types a list. The calculations already say which product
and which pages.

Decision:

* **The list comes from the calculations**, not from a list people keep. The
  same product from the same pages is one row. People leave out rows, and choose
  between the page that names the product and every page the calculation names.
* **A row says what is wrong with it.** A document the project does not have, or
  has at another edition, is listed with the reason and stays out. Pages that
  SES could not check are in, and marked.
* **Pages are copied, not drawn**: the text stays sharp and can be searched. Only
  what a page needs comes along. Links are dropped, and a layer that was off
  stays off.
* **The cover** lists each product, the calculations, the source and the page,
  with links and bookmarks.
* **Filed, it is one document with editions**, in the folder Submittals. A frozen
  one is left alone and the next is a new document.
* **PDFs are parsed with lopdf's `nom_parser`** everywhere. On the Simpson
  catalog the parser used before took 10 s, and this one 0.2 s.

Consequences:

* A product that no calculation names, such as a connector picked in a drafting
  detail, is not in it.
* A product's footnotes on another page come only with every page.
* A locked PDF cannot be taken apart. Its pages are added by hand.
* The marks people drew on the catalog are not in it.
