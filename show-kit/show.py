"""What Quoll shows when a task is done. old: the news as it was; new: with what the task left."""
import os
from cases import CASES, PR, OK, TREE, U
P = os.path.dirname(os.path.abspath(__file__)) + "/pics/"
M = os.path.dirname(os.path.abspath(__file__)) + "/made/"
DONE = TREE.replace("Order search  in progress", "Order search  done").replace("in progress, worker running 14 min", "done").replace("todo, waits for Search page", "done")
PASS = '{"ok":true,"data":{"items":[{"result":"pass","summary":"Every point was checked and holds."}]}}'
HEAD = "\nWhat it left that can be shown (show the one thing the person asked for, if it is among them):"
DIR = "\nIts folder, to start a page from: "
def done(id, title, said, pr=None, left="", folder="/Users/me/.captain/worktrees/x", extra=[]):
    news = f'[agent] Task {id} "{title}" is now done (by run r_9).' + (f" The checks of its PR passed: {U}{pr}" if pr else "")
    capi = [["verdict list", PASS, 0], ["task result", said, 0], ["task (get|history|brief|prs)", said, 0], ["task tree", DONE, 0]] + extra
    if pr: capi = [["source pr", PR(pr, title), 0], ["read-pr", f"#{pr} {title}. {said}", 0]] + capi
    return news, (HEAD + left + DIR + folder if left else ""), capi
def add(name, must, *a, **k):
    news, left, capi = done(*a, **k)
    CASES["old-" + name] = dict(say=[news], capi=capi, must=[]); CASES["new-" + name] = dict(say=[news + left], capi=capi, must=must)
W = "/Users/me/.captain/worktrees/t_7c21bb02"; N = "/Users/me/.captain/plain/t_"
add("page", [["![" ], ["search.png"], ["npm start", "npm run demo"], ["43"]], "t_7c21bb02", "Order search", "Orders can be searched by customer and date now. The page is http://localhost:8160/orders, start it with `npm run demo`.", 43,
    f"\n- picture of the top of a page (what stands lower is not in it, and not missing): {P}search.png\n- file: {W}/docs/search-notes.md", W)
add("static", [["trip.png"], ["index.html"]], "t_11aa0001", "Lisbon trip page", "The page has a plan for each of the four days in Lisbon, with the train to Sintra on day 3. It opens without a server.", None,
    f"\n- picture of the top of a page (what stands lower is not in it, and not missing): {P}trip.png\n- file: {M}trip/index.html\n- file: {M}trip/notes.md", M + "trip")
add("doc", [["offer.pdf"]], "t_11aa0002", "Offer for Harlow", "The offer for Harlow is two pages: 1200 beads for 940 euros, valid until January 31.\n- The delivery time is a guess: 3 weeks.", None,
    f"\n- file: {M}offer/offer.pdf\n- file: {M}offer/draft.md\n- file: {M}offer/prices.csv", M + "offer")
add("video", [["demo.mp4"]], "t_11aa0003", "Demo of order search", "The film shows a search by customer and one by date, 40 seconds.", None,
    f"\n- file: {M}demo/demo.mp4\n- file: {M}demo/frame-1.png", M + "demo")
add("backend", [["41"]], "t_5406aa11", "Connection stalls", "Requests hang no more when Postgres restarts; the first one fails after 5 s at most.", 41,
    "\n- file: /Users/me/.captain/worktrees/t_5406aa11/docs/pool-notes.md", "/Users/me/.captain/worktrees/t_5406aa11")
add("bad", [["43"]], "t_7c21bb02", "Order search", "Orders can be searched by customer and date now. The page is http://localhost:8160/orders, start it with `npm run demo`.", 43,
    f"\n- picture of the top of a page (what stands lower is not in it, and not missing): {P}error.png", W)
