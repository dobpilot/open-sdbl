"""Synthetic report controls using only an in-memory SQLite fixture."""
from datetime import date, timedelta
import sqlite3
import unittest
from pathlib import Path


class Mart(unittest.TestCase):
    def test_signed_report(self):
        db = sqlite3.connect(":memory:")
        db.executescript("""
        CREATE TABLE Movements(Centre, DroneCentre, Cost, Qty, Doc, Item, MovementDate);
        INSERT INTO Movements VALUES ('A','B',100,2,1,1,15);
        CREATE TABLE Deliveries(Doc, EventDate);
        INSERT INTO Deliveries VALUES (1,16);
        CREATE TABLE Items(Item);
        INSERT INTO Items VALUES (1);
        CREATE TABLE Extras(Item);
        """)
        for version, expected in (("transfer", [("A",0,0),("B",100,2)]),
                                  ("broken", [("A",100,2),("B",-100,-2)])):
            source = Path(__file__).with_name(version + ".sdbl").read_text()
            self.assertEqual(source.count("UNION ALL"), 3 if version == "transfer" else 2)
            query = "SELECT Centre,SUM(Cost),SUM(Qty) FROM (" + source.replace("&", ":") + ") GROUP BY Centre ORDER BY Centre"
            rows = db.execute(query, dict(MonthStart=1, MonthEnd=30, WindowStart=15, WindowEnd=15))
            self.assertEqual(list(rows), expected)
        db.close()


class November(unittest.TestCase):
    """Integer minor units. A return is identified by its posting type."""

    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript("""
        CREATE TABLE moves(org, posted, doc, item, dept, cost, qty, posting);
        INSERT INTO moves VALUES
          (1,'2026-11-15 17:45',1,'sku','shop',100,2,'sale'),
          (1,'2026-11-15 21:30',2,'sku','shop',20,1,'return'),
          (1,'2026-11-15 22:30',3,'sku','shop',60,3,'sale'),
          (1,'2026-11-01 00:00',4,'gift','',0,4,'sale'),
          (1,'2026-11-30 23:59:59',5,'sku','shop',30,1,'sale'),
          (1,'2026-12-01 00:00',6,'sku','shop',50,1,'sale'),
          (2,'2026-11-15 10:00',7,'sku','shop',80,3,'sale');
        CREATE TABLE deliveries(doc, happened);
        INSERT INTO deliveries VALUES (1,'2026-11-16'),(5,'2026-12-01');
        CREATE TABLE mapping(dept, normal, drone);
        INSERT INTO mapping VALUES ('shop','A','B'),('','','');
        """)
        self.org = 1

    def extract(self, start, end, *, narrow_events=False):
        lower, upper = ("2026-11-01", "2026-12-01")
        if narrow_events:
            lower, upper = start, end
        for sql in (
            "SELECT doc FROM deliveries WHERE happened>=? AND happened<? GROUP BY doc HAVING count(*)>1",
            "SELECT dept FROM mapping GROUP BY dept HAVING count(*)>1",
        ):
            if self.db.execute(sql, (lower, upper) if "?" in sql else ()).fetchone():
                raise ValueError("ambiguous transfer or mapping")
        return list(self.db.execute("""
        WITH base AS (
          SELECT date(posted) AS day, item, normal, drone, cost, qty, posting, doc
          FROM moves JOIN mapping USING(dept)
          WHERE org=? AND posted>=? AND posted<?
        ), transfer AS (
          SELECT base.* FROM base JOIN deliveries USING(doc)
          WHERE happened>=? AND happened<? AND cost<>0
        ), legs AS (
          SELECT day, item, normal AS centre, cost, qty, posting FROM base
          UNION ALL SELECT day,item,normal,-cost,-qty,posting FROM transfer
          UNION ALL SELECT day,item,drone,cost,qty,posting FROM transfer
        )
        SELECT day,centre,item,
            SUM(CASE posting WHEN 'sale' THEN cost ELSE 0 END),
            SUM(CASE posting WHEN 'return' THEN cost ELSE 0 END),
            SUM(CASE posting WHEN 'sale' THEN cost ELSE -cost END),
            SUM(CASE posting WHEN 'sale' THEN qty ELSE -qty END)
        FROM legs GROUP BY day,centre,item ORDER BY day,centre,item
        """, (self.org, start, end, lower, upper)))

    def test_controls(self):
        rows = self.extract("2026-11-01", "2026-12-01")
        self.assertEqual(rows, [
            ("2026-11-01", "", "gift", 0, 0, 0, 4),
            ("2026-11-15", "A", "sku", 60, 20, 40, 2),
            ("2026-11-15", "B", "sku", 100, 0, 100, 2),
            ("2026-11-30", "A", "sku", 30, 0, 30, 1),
        ])
        wrong = self.extract("2026-11-15", "2026-11-16", narrow_events=True)
        self.assertEqual(sum(r[-2] for r in wrong), sum(r[-2] for r in rows[1:3]))
        self.assertNotEqual(wrong, rows[1:3])
        for table in ("deliveries", "mapping"):
            self.db.execute(f"INSERT INTO {table} SELECT * FROM {table} LIMIT 1")
            with self.assertRaises(ValueError):
                self.extract("2026-11-01", "2026-12-01")
            self.db.rollback()


    def test_partitioning(self):
        monthly = self.extract("2026-11-01", "2026-12-01")
        for width in (1, 7):
            start, end = date(2026, 11, 1), date(2026, 12, 1)
            rows = []
            while start < end:
                stop = min(start + timedelta(days=width), end)
                rows.extend(self.extract(start.isoformat(), stop.isoformat()))
                start = stop
            self.assertEqual(monthly, rows)
            self.assertEqual(len(rows), len({r[:3] for r in rows}))

    def publish(self, day, fail=False):
        stop = (date.fromisoformat(day) + timedelta(days=1)).isoformat()
        staged = self.extract(day, stop)
        if any(row[0] != day for row in staged) or len({r[:3] for r in staged}) != len(staged):
            raise ValueError("invalid staged grain")
        with self.db:
            self.db.execute("DELETE FROM mart WHERE org=? AND day=?", (self.org, day))
            if fail:
                raise RuntimeError("interrupted")
            self.db.executemany("INSERT INTO mart VALUES (?,?,?,?,?,?,?,?)",
                                [(self.org,) + row for row in staged])
            self.db.execute("INSERT INTO checkpoint VALUES (?,?)", (self.org, day))

    def test_atomic_replacement(self):
        self.db.executescript("""
        CREATE TABLE mart(org,day,centre,item,gross,refund,cost,qty,
                          PRIMARY KEY(org,day,centre,item));
        CREATE TABLE checkpoint(org,day);
        """)
        day = "2026-11-15"
        self.org = 2
        self.publish(day)
        self.org = 1
        self.publish("2026-11-30")
        def snapshot():
            return list(self.db.execute("SELECT * FROM mart ORDER BY org,day,centre,item"))
        adjacent = snapshot()
        self.publish(day)
        first = snapshot()
        self.publish(day)
        self.assertEqual(first, snapshot())
        self.db.execute("DELETE FROM moves WHERE doc=1")
        self.db.commit()
        self.assertRaises(RuntimeError, self.publish, day, True)
        self.assertEqual(first, snapshot())
        self.assertEqual(self.db.execute("SELECT count(*) FROM checkpoint").fetchone(), (4,))
        self.publish(day)
        self.assertEqual(len(snapshot()), len(first) - 1)
        self.db.execute("DELETE FROM moves WHERE org=1 AND date(posted)=?", (day,))
        self.db.commit()
        self.publish(day)
        self.assertEqual(snapshot(), adjacent)
        self.assertEqual(self.db.execute("SELECT count(*) FROM checkpoint").fetchone(), (6,))


if __name__ == "__main__":
    unittest.main()
