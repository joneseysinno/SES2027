# 0055 Stage pages sit side by side, or the closed one is a tab on the right

Status: Accepted 2026-12-14; order and tab choice amended by ADR 0062 (document order, every page a tab, choice kept by label)
Context: An analysis sheet is two pages in one stage: the inputs, and the
results (a criteria sheet calls the second page Sheet). The stage laid them
out with `repeat(auto-fit, minmax(560px, 1fr))` and a single `1fr` row.
When the stage was narrower than two columns, the results page moved to a
second row that the row size could not hold, and it painted over the inputs.
Below a 1199px viewport the pages stacked and their sticky headers covered
each other. The same grid is what every other stage uses.

Decision: pages in a stage sit side by side when each one can be at least
520px wide, with 16px between them. Two pages need 1056px of stage, three
1592px, four 2128px. The stage's own width decides, not the window, so a
sidebar or the history tree counts. When they do not fit, one page fills
the stage and each closed page is a vertical tab on the right edge. The
inputs stay open until a tab is chosen. A page with no title is labeled
Inputs; a results page uses its title (Results, Sheet). Opening a tab leaves
the page mounted, so typed values stay, and leaving the inputs still
commits. Printing shows every page.

Consequences: a narrow sheet no longer covers its inputs. Widening the
window brings the results back beside them, with no tab. Pods are unchanged
(ADR 0030): they still stack, and inputs stay one column. Code library
contents and a provision use the same rule, because they are pages in a
stage too.
