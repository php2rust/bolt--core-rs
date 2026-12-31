#!/usr/bin/env python3
"""Compares the GraphQL API of the port with that of Bolt: the answers, and for
changes the rows of the database.

    python3 compare/graphql.py [--show N] [--only TEXT]

The servers and the variables are those of `editor.py`. As `api_writes.py`, the
program gives the user `eddie` the role ROLE_WEBSERVICE and takes it away at
the end. The texts of the errors that the check of a query finds are those of
the GraphQL library of each server, so the program compares only that there is
an error.
"""

import json
import sys
import urllib.parse

import api_writes
from api_writes import Clients, basic
from servers import run

PAGE = "edges{cursor node{id}} totalCount pageInfo{endCursor startCursor hasNextPage hasPreviousPage}"
RECORD = "id _id contentType status createdAt modifiedAt publishedAt depublishedAt taxonomyValues authorName __typename"
INPUT = 'contentType:"pages",status:"draft",createdAt:"2020-01-02T03:04:05+00:00"'
FIELD = f'name:"content",value:["x"],content:{{{INPUT}}}'
ENDS = 'fromContent:"/api/contents/5",toContent:"/api/contents/23"'
QUERIES = [
    *(f'{{content(id:"/api/contents/{n}"){{{RECORD}}}}}' for n in [1, 2, 3, 9, 20, 40, 74, 104, 122, 140, 9999, 0, "abc"]),
    *(f'{{content(id:"/api/contents/{n}"){{fieldValues extras}}}}' for n in [1, 2, 3, 20, 40, 74, 122, 140]),
    *(f'{{field(id:"/api/fields/{n}"){{name type definition __typename}}}}' for n in [1, 2, 30, 120, 400, 700, 1000, 99999]),
    *(f'{{relation(id:"/api/relations/{n}"){{id fromContent{{id}} toContent{{id}}}}}}' for n in [1, 2, 3, 100, 9999]),
    '{node(id:"/api/contents/3"){id __typename ... on Content{status}}}',
    '{node(id:"/api/relations/1"){id ... on Relation{fromContent{id}}}}',
    '{node(id:"/api/contents/9999"){id}}',
    '{a:content(id:"/api/contents/3"){x:id} b:content(id:"/api/contents/9999"){id}}',
    '{content(id:"/api/contents/3"){id @skip(if:true) _id @include(if:true)}}',
    'query A{content(id:"/api/contents/3"){...F}} fragment F on Content{id status}',
    "{__typename}",
    *(f"{{contents{arguments}{{{PAGE}}}}}" for arguments in [
        "", "(first:2)", "(first:0)", "(first:200)", "(last:2)", "(last:0)", "(last:500)", '(first:2,after:"MQ==")',
        '(after:"OTk=")', '(after:"OTQ=")', '(after:"LTE=")', '(after:"")', '(first:2,before:"NQ==")',
        '(last:2,before:"NQ==")', '(first:2,before:"MQ==")', '(last:5,before:"MQ==")', '(before:"MA==")',
        '(before:"NQ==")', '(before:"")', '(first:null)', "(id:3)", "(id_list:[3,5])", "(id_list:3)", "(id_list:[])",
        '(contentType:"entries")', '(contentType:"nothing")', '(contentType_list:["pages","entries"],first:3)',
        '(contentType:"")', '(status:"published",first:1)', '(status:"draft")', '(status:null)', '(title:"zzz")',
        '(status_list:["draft","published"],first:1)', '(first:10,contentType:"pages",after:"OQ==")',
    ]),
    *(f"{{relations{arguments}{{{PAGE}}}}}" for arguments in ["", "(first:3)", "(position:0,first:1)", "(id:1)"]),
    *(f"{{fields{arguments}{{edges{{node{{name type}}}} totalCount}}}}" for arguments in [
        '(name:"title")', "(id:30)", '(name_list:["title","slug"],first:3)', "(version:1)",
    ]),
]
# Both servers find an error before they answer.
WRONG = [
    "{nope}", "{content{id}}", "{contents{edges{node}}}", '{content(id:"/api/contents/3"){id{x}}}',
    '{content(id:"/api/contents/3",x:1){id}}', "query($i:ID!){content(id:$i){id}}", "query($i:Nope){content(id:$i){id}}",
    '{content(id:"/api/contents/3"){...F}}', "fragment F on Content{id} {__typename}", '{contents(first:"2"){totalCount}}',
    "{contents(first:2.5){totalCount}}", "{contents(title:5){totalCount}}", "{__typename @nope}", "{", "", "x", "subscription{x}",
    '{content(id:"/api/contents/3"){fields}}', "query A{__typename} query B{__typename}", "{__schema{types{name}}}",
    '{__type(name:"Content"){name}}', "mutation{nope}", 'mutation{update_contentContent(input:{id:"x"}){content{id}}}',
]
CHANGES = [
    f'mutation{{update_relationRelation(input:{{id:"/api/relations/1",{ENDS},position:4}}){{relation{{id}}}}}}',
    f'mutation{{update_relationRelation(input:{{id:"/api/relations/1",{ENDS},position:4,clientMutationId:"m"}})'
    "{relation{id toContent{id}} clientMutationId}}",
    f'mutation{{delete_relationRelation(input:{{id:"/api/relations/1",{ENDS},position:4}}){{relation{{id}} clientMutationId}}}}',
    f'mutation{{delete_relationRelation(input:{{id:"/api/relations/9999",{ENDS},position:4}}){{relation{{id}}}}}}',
    f'mutation{{delete_contentContent(input:{{id:"/api/contents/3",{INPUT},clientMutationId:"m"}}){{content{{id}} clientMutationId}}}}',
    f'mutation{{delete_contentContent(input:{{id:"/api/contents/9",{INPUT}}}){{content{{id}}}}}}',
    f'mutation{{update_contentContent(input:{{id:"/api/contents/9999",{INPUT}}}){{content{{id}}}}}}',
]
BETTER = {
    "a query of members that Bolt can not give": [
        '{relation(id:"/api/relations/1"){fromContent{_id status}}}', '{node(id:"/api/fields/30"){id}}',
        '{field(id:"/api/fields/30"){id}}', '{field(id:"/api/fields/1563"){name type}}',
        '{fields(sortorder:0,first:2){edges{node{name type}}}}', '{relations(fromContent:"5"){edges{node{id}}}}',
        f'mutation{{delete_contentContent(input:{{id:"/api/contents/3",{INPUT}}}){{content{{status}}}}}}',
    ],
    "a change that Bolt can not make": [
        f'mutation{{update_contentContent(input:{{id:"/api/contents/3",{INPUT}}}){{content{{id status createdAt}}}}}}',
        f'mutation{{update_fieldField(input:{{id:"/api/fields/30",{FIELD}}}){{field{{name}}}}}}',
        f'mutation{{delete_fieldField(input:{{id:"/api/fields/30",{FIELD}}}){{field{{name}}}}}}',
    ],
    "another text of the error": [
        '{content(id:"/api/fields/30"){id}}', '{content(id:"3"){id}}', "{content(id:3){id}}", '{node(id:"x"){id}}',
        '{contents(first:-1){totalCount}}', '{contents(last:-1){totalCount}}', '{contents(after:"LTU="){totalCount}}',
    ],
    "Bolt gives a cursor that is not that of the record": [
        "{contents(last:2){edges{cursor}}}", '{contents(last:3,after:"NQ=="){edges{cursor}}}',
        '{contents(first:2,after:"garbage"){edges{cursor}}}', '{contents(first:2,before:"NQ=="){edges{cursor}}}',
    ],
}
KNOWN = {query: reason for reason, queries in BETTER.items() for query in queries}
KNOWN |= {
    'wrong {__type(name:"Content"){name}}': "the port has the error in the part of the answer",
    '{"query":5} as application/json': "Bolt fails",
    '{"query":5} as application/json; charset=utf-8': "Bolt fails",
}


def send(method, path="", body=None, wrong=False, **headers):
    sent = {"Accept": "*/*", **{name.replace("_", "-"): value for name, value in headers.items()}}

    def step(browser):
        data = None if body is None else body.encode()
        status, kept, text = browser.ask(method, f"/api/graphql{path}", data, sent)
        if wrong and text.startswith('{"errors":[') and '"data"' not in text:
            text = "an error"
        return status, kept, text

    return f"{method} graphql{path}", step


def post(query, wrong=False, **more):
    body = json.dumps({"query": query, **more.pop("body", {})})
    return send("POST", body=body, wrong=wrong, Content_Type="application/json", **more)


def cases():
    for query in [*QUERIES, *(query for queries in BETTER.values() for query in queries)]:
        yield query, "eddie", [post(query)]
    for query in WRONG:
        yield f"wrong {query}", "eddie", [post(query, wrong=True)]
    for query in CHANGES:
        yield query, "eddie", [post(query), send("GET", "?query={relations(first:1){totalCount}}")]
        for user in [None, "john_editor"]:
            yield f"{query} by {user}", "", [post(query, **(basic(user) if user else {}))]
    named = 'query A{__typename} query B($i:ID!){content(id:$i){id}}'
    ids = '{"i":"/api/contents/3"}'
    for title, body in {
        "variables": {"operationName": "B", "variables": json.loads(ids)},
        "variables as text": {"operationName": "B", "variables": ids},
        "wrong variables": {"operationName": "B", "variables": "{"},
        "empty variables": {"operationName": "A", "variables": ""},
        "no variables": {"operationName": "A", "variables": None},
        "too many variables": {"operationName": "A", "variables": {"x": 1}},
    }.items():
        yield title, "", [post(named, body=body)]
    for title, body in {
        "a variable is missing": {"operationName": "B"},
        "a variable is null": {"operationName": "B", "variables": {"i": None}},
        "another operation": {"operationName": "C"},
    }.items():
        yield title, "", [post(named, wrong=True, body=body)]
    for parameters in [
        {"query": "{__typename}"}, {}, {"query": ""}, {"variables": "{"}, {"query": named, "operationName": "A"},
        {"query": named, "operationName": "B", "variables": ids}, {"query": "{__typename}", "variables": "5"},
    ]:
        path = "?" + urllib.parse.urlencode(parameters)
        for method in ["GET", "POST", "PUT", "DELETE", "HEAD", "OPTIONS"]:
            yield f"{method} {path}", "", [send(method, path, wrong=parameters.get("query") == "")]
    for kind in ["application/json", "application/json; charset=utf-8", "application/graphql", "text/plain",
                 "application/x-www-form-urlencoded", "multipart/form-data; boundary=x"]:
        for body in ["{", "[1]", "{}", "{__typename}", '{"query":"{__typename}"}', '{"query":5}', "query=x"]:
            step = send("POST", body=body, wrong=":5" in body, Content_Type=kind)
            yield f"{body} as {kind}", "", [step]
    yield "text/html", "", [send("GET", "?query={__typename}", Accept="text/html")]


if __name__ == "__main__":
    sys.exit(api_writes.with_role(lambda: run(cases(), KNOWN, servers=Clients)))
