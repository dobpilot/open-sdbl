"""Check sanitized dispatch events from the AI Factory acceptance exercise."""
import json
import sys
import unittest
from copy import deepcopy


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(events):
    pending, approved, dispatched, closed = {}, set(), {}, set()
    for event in events:
        ticket, kind = event["ticket"], event["event"]
        if kind == "pending":
            require(ticket not in pending and not event["executed"], "invalid pending")
            pending[ticket] = event["call"]
            continue
        require(ticket in pending, "unknown ticket")
        if kind == "approve":
            require(event["scope"] == pending[ticket]["scope"], "wrong scope")
            require(ticket not in closed, "closed ticket")
            approved.add(ticket)
        elif kind in ("cancel", "expire"):
            require(ticket not in dispatched, "already dispatched")
            closed.add(ticket)
        elif kind == "dispatch":
            require(ticket in approved and ticket not in closed, "no approval")
            require(ticket not in dispatched, "duplicate dispatch")
            require(event["call"] == pending[ticket], "changed call")
            dispatched[ticket] = event["call"]
        elif kind in ("unknown", "completed", "failed"):
            require(ticket in dispatched and ticket not in closed, "invalid outcome")
            closed.add(ticket)
        else:
            raise ValueError("unknown event")
    require(closed == pending.keys(), "unfinished replay")
    return len(dispatched)


def replay():
    call = dict(scope=["demo", "analyst", "session"], tool="explain_query",
                args=dict(query="ВЫБРАТЬ &Имя // " + "номер " * 800,
                          parameters=[dict(name="Имя", value=dict(type="number", unscaled=1))],
                          native_plan=True))
    approval = dict(event="approve", ticket="a", scope=call["scope"])
    return [dict(event="pending", ticket="a", call=call, executed=False,
                 preview=call["args"]["query"][:160]), approval, approval,
            dict(event="dispatch", ticket="a", call=deepcopy(call)),
            dict(event="unknown", ticket="a")]


def correlate(calls, observations):
    def index(rows):
        result = {}
        for row in rows:
            key = row.get("tool_call_id")
            require(key and key not in result, "unresolved call id")
            result[key] = row
        return result

    requests, responses = index(calls), index(observations)
    require(requests.keys() == responses.keys(), "missing observation")
    pairs = []
    for key, call in requests.items():
        response = responses[key]
        require(call["tool"] == response["tool"], "tool mismatch")
        if call["tool"] == "report_datasets":
            require(call["args"].get("offset", 0) == response["result"]["offset"],
                    "offset mismatch")
            require(call["args"].get("dataset_index", 0) == response["result"]["dataset_index"],
                    "dataset mismatch")
        if call["tool"] == "describe_object":
            require(call["args"]["name"] == response["result"]["name"], "object mismatch")
        pairs.append((call, response))
    return pairs


class Replay(unittest.TestCase):
    def test_concurrent(self):
        calls = [dict(tool_call_id=str(i), tool="report_datasets", args=dict(offset=i, dataset_index=0))
                 for i in (4000, 8000, 12000)]
        calls += [dict(tool_call_id=n, tool="describe_object", args=dict(name=n))
                  for n in ("Справочник.А", "Перечисление.Б")]
        results = [dict(tool_call_id=c["tool_call_id"], tool=c["tool"], result=c["args"].copy())
                   for c in reversed(calls)]
        self.assertEqual(len(correlate(calls, results)), 5)
        for broken in (results[1:], results + results[:1]):
            self.assertRaises(ValueError, correlate, calls, broken)
        results[-1]["result"]["offset"] = 12000
        self.assertRaises(ValueError, correlate, calls, results)
        results[0].pop("tool_call_id")
        self.assertRaises(ValueError, correlate, calls, results)

    def test_long_call(self):
        events = replay()
        self.assertEqual(verify(events), 1)
        for key in ("query", "native_plan", "parameters"):
            changed = replay()
            changed[3]["call"]["args"][key] = None
            self.assertRaises(ValueError, verify, changed)
        self.assertRaises(ValueError, verify, events + [events[3]])
        self.assertRaises(ValueError, verify, events[:4] + events[3:])
        for event in ("expire", "cancel"):
            stopped = [events[0], dict(ticket="a", event=event)]
            self.assertEqual(verify(stopped), 0)
            self.assertRaises(ValueError, verify, stopped + events[1:])
        events[0]["executed"] = True
        self.assertRaises(ValueError, verify, events)


def acceptance(trace):
    if trace.get("origin") != "host":
        return "pending"
    for interface in ("mcp", "openapi"):
        evidence = trace.get(interface)
        if not evidence:
            return "pending"
        events = evidence["events"]
        require(verify(events) == 1, "expected one approved dispatch")
        active = next(e["ticket"] for e in events if e["event"] == "dispatch")
        actions = [e for e in events if e["ticket"] == active]
        pending = actions[0]
        require(len(pending["call"]["args"]["query"]) > 2000, "missing long payload")
        require(len(pending["preview"]) <= 160, "missing shortened preview")
        require(sum(e["event"] == "approve" for e in actions) == 2, "repeat approval missing")
        require({"cancel", "expire", "unknown"} <= {e["event"] for e in events},
                "incomplete host scenarios")
        for view in ("trace", "export", "context"):
            pairs = correlate(evidence["calls"], evidence[view])
            offsets = {c["args"]["offset"] for c, _ in pairs if c["tool"] == "report_datasets"}
            names = {c["args"]["name"] for c, _ in pairs if c["tool"] == "describe_object"}
            require({4000, 8000, 12000} <= offsets and len(names) >= 2, "missing calls")
    return "host traces verified"


class Evidence(unittest.TestCase):
    def test_missing_external_evidence(self):
        self.assertEqual(acceptance({}), "pending")
        self.assertEqual(acceptance({"origin": "simulation", "mcp": replay()}), "pending")
        self.assertEqual(acceptance({"origin": "host"}), "pending")


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1].endswith(".json"):
        with open(sys.argv[1], encoding="utf-8") as file:
            print(acceptance(json.load(file)))
    else:
        print("Simulation only. External acceptance pending.")
        unittest.main()
