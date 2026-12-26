# 0219 The pages fit a phone

Date: 2026-12-26. Status: accepted (aj asked for SES to work on a desktop, the web and a phone, with a similar look and feel; the layout here is our choice).
Builds on 0055 and 0062 (pages in a stage) and 0187 (the 3D window on narrow screens).

## Why

The 3D window folds up for a phone. Every other page kept the 272 px side menu, so on a phone 118 px were left for the page.

## Decided

- **One set of pages, folded by the stylesheet.** No page has a phone version. The rules are at the end of `ses.css`, under "Narrow screens", and use the widths of the 3D window: under 840 px, and under 600 px. A phone on its side (touch, under 560 px high) counts as narrow.
- **Narrow:** the side menu is behind a button in a strip at the top (`ses_ui::MenuBar`, first in `.app`). It closes on a tap outside it, or when it takes the person somewhere. Save history lies over the page. A wide table moves sideways in its own box, so the page never does.
- **Phone:** the four categories are one row with an icon over each name, and the open one's sheets drop down across the screen. A sheet's pages are tabs over it, not down its side. A page's title, buttons and notices scroll away with it.
- **Touch:** boxes, buttons and rows are bigger. Boxes have 16 px type, because a phone zooms the page in on smaller ones.
- A wide screen looks as it did.

## Not done

- There is no phone app or web address yet: the desktop app is the only shell. A web shell puts `MenuBar` first in `.app` and gets the rest from the stylesheet.
- The big input tables (loads, supports) are swiped sideways on a phone, not laid out as cards.
- The pages of the other suites get the menu, the spacing and the scrolling tables. They were not checked one by one.
