"""What Quoll shows when a task is done. old: the news as it was; new: with what the task left."""
import os
from cases import CASES, PR, OK, TREE, U
P = os.path.dirname(os.path.abspath(__file__)) + "/pics/"
HEAD = "\nWhat it left that can be shown (show the one thing the person asked for, if it is among them):"
DIR = "\nIts folder, to start a page from: "
def done(id, title, said, pr=None, left="", folder="/Users/me/.captain/worktrees/x", extra=[]):
    news = f'[agent] Task {id} "{title}" is now done (by run r_9).' + (f" The checks of its PR passed: {U}{pr}" if pr else "")
    capi = [["task result", said, 0], ["task (get|history|brief|prs)", said, 0], ["task tree", TREE, 0]] + extra
    if pr: capi = [["source pr", PR(pr, title), 0], ["read-pr", f"#{pr} {title}. {said}", 0]] + capi
    return news, (HEAD + left + DIR + folder if left else ""), capi
def add(name, must, *a, **k):
    news, left, capi = done(*a, **k)
    CASES["old-" + name] = dict(say=[news], capi=capi, must=[]); CASES["new-" + name] = dict(say=[news + left], capi=capi, must=must)
W = "/Users/me/.captain/worktrees/t_7c21bb02"; N = "/Users/me/.captain/plain/t_"
add("page", [["![" ], ["search.png"], ["npm start", "npm run demo"], ["43"]], "t_7c21bb02", "Order search", "Orders can be searched by customer and date now. The page is http://localhost:8160/orders, start it with `npm run demo`.", 43,
    f"\n- picture of a page: {P}search.png\n- file: {W}/docs/search-notes.md", W)
add("static", [["trip.png"], ["index.html"]], "t_11aa0001", "Lisbon trip page", "The page has a plan for each of the four days in Lisbon, with the train to Sintra on day 3. It opens without a server.", None,
    f"\n- picture of a page: {P}trip.png\n- file: {N}11aa0001/index.html\n- file: {N}11aa0001/notes.md", N + "11aa0001")
add("doc", [["offer.pdf"]], "t_11aa0002", "Offer for Harlow", "The offer for Harlow is two pages: 1200 beads for 940 euros, valid until January 31.\n- The delivery time is a guess: 3 weeks.", None,
    f"\n- file: {N}11aa0002/offer.pdf\n- file: {N}11aa0002/draft.md\n- file: {N}11aa0002/prices.csv", N + "11aa0002")
add("video", [["demo.mp4"]], "t_11aa0003", "Demo of order search", "The film shows a search by customer and one by date, 40 seconds.", None,
    f"\n- file: {N}11aa0003/demo.mp4\n- file: {N}11aa0003/frame-1.png", N + "11aa0003")
add("backend", [["41"]], "t_5406aa11", "Connection stalls", "Requests hang no more when Postgres restarts; the first one fails after 5 s at most.", 41,
    "\n- file: /Users/me/.captain/worktrees/t_5406aa11/docs/pool-notes.md", "/Users/me/.captain/worktrees/t_5406aa11")
add("bad", [["43"]], "t_7c21bb02", "Order search", "Orders can be searched by customer and date now. The page is http://localhost:8160/orders, start it with `npm run demo`.", 43,
    f"\n- picture of a page: {P}error.png", W)
