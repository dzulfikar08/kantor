#!/usr/bin/env python3
"""Synthetic questionnaire exports for the questionnaire import tests.

Writes crates/kantor_stats/tests/data/survey_import/*.csv (Google Forms and
Microsoft Forms exports in Indonesian and English, a messy Excel CSV and a
paper survey with a section row) and expected.json: for each file, the
constructs the import should find, the items to reverse-code, and
Cronbach's alpha of each construct computed here from the coded answers,
so the Rust test checks the import's coding end to end.

Every respondent is made up (names from a short list, emails on
example.com). Run: python3 -I tools/stats/survey_fixtures.py
"""

import csv
import io
import json
import math
import os
import random

OUT = os.path.join(
    os.path.dirname(os.path.abspath(__file__)),
    "..", "..", "crates", "kantor_stats", "tests", "data", "survey_import",
)

FIRST = ["Andi", "Budi", "Citra", "Dewi", "Eka", "Fajar", "Gita", "Hadi", "Indah", "Joko",
         "Kartika", "Lestari", "Made", "Nur", "Oki", "Putri", "Rizki", "Sari", "Tono", "Wulan"]
LAST = ["Pratama", "Saputra", "Lestari", "Wijaya", "Hidayat", "Nugroho", "Rahmawati",
        "Siregar", "Utami", "Santoso"]


def clamp(x, lo, hi):
    return max(lo, min(hi, x))


def item(rng, f, points, noise=0.75):
    """A rating from latent f (about N(0,1)) on a 1..points scale."""
    mid = (points + 1) / 2
    return int(clamp(round(mid + 0.95 * f * (points - 1) / 4 + rng.gauss(0, noise)), 1, points))


def alpha(rows):
    """Cronbach's alpha over complete rows (lists of numbers)."""
    rows = [r for r in rows if all(v is not None for v in r)]
    n, k = len(rows), len(rows[0])

    def var(xs):
        m = sum(xs) / len(xs)
        return sum((x - m) ** 2 for x in xs) / (len(xs) - 1)

    items = sum(var([r[j] for r in rows]) for j in range(k))
    total = var([sum(r) for r in rows])
    return k / (k - 1) * (1 - items / total), n


def write(name, header_rows, rows, delimiter=",", bom=False):
    buf = io.StringIO()
    w = csv.writer(buf, delimiter=delimiter, lineterminator="\r\n")
    for h in header_rows:
        w.writerow(h)
    for r in rows:
        w.writerow(["" if v is None else v for v in r])
    data = buf.getvalue()
    with open(os.path.join(OUT, name), "w", encoding="utf-8-sig" if bom else "utf-8",
              newline="") as f:
        f.write(data)


def person(rng, i):
    first, last = rng.choice(FIRST), rng.choice(LAST)
    return f"{first} {last}", f"{first.lower()}.{last.lower()}{i}@example.com"


def gforms_id(rng):
    """Google Forms, Indonesian: item codes in the questions, five-point
    agreement words, a negatively worded item, checkboxes, duplicates."""
    words = {5: "Sangat Setuju", 4: "Setuju", 3: "Netral", 2: "Tidak Setuju",
             1: "Sangat Tidak Setuju"}
    x1 = ["Tampilan aplikasi mudah dipahami", "Proses pembayaran mudah dilakukan",
          "Fitur pencarian membantu saya", "Saya tidak mudah menemukan produk yang saya cari",
          "Aplikasi mudah dipelajari"]
    x2 = ["Penjual memberikan informasi yang jujur", "Saya yakin data saya aman",
          "Ulasan pembeli dapat dipercaya", "Platform menjamin pengembalian dana"]
    y = ["Saya memutuskan membeli melalui aplikasi ini", "Saya akan membeli lagi",
         "Saya merekomendasikan aplikasi ini kepada teman", "Saya puas dengan keputusan saya"]
    header = (["Stempel waktu", "Alamat email", "Nama Lengkap", "Jenis Kelamin", "Usia",
               "Semester", "Media sosial yang Anda gunakan untuk belanja"]
              + [f"X1.{i + 1} {q}" for i, q in enumerate(x1)]
              + [f"X2.{i + 1} {q}" for i, q in enumerate(x2)]
              + [f"Y.{i + 1} {q}" for i, q in enumerate(y)]
              + ["Saran untuk aplikasi"])
    socials = ["Instagram", "TikTok", "Facebook", "WhatsApp", "X (Twitter)"]
    ages = ["< 20 tahun", "20 - 22 tahun", "23 - 25 tahun", "> 25 tahun"]
    rows, coded = [], []
    for i in range(118):
        f1 = rng.gauss(0, 1)
        f2 = 0.5 * f1 + math.sqrt(0.75) * rng.gauss(0, 1)
        fy = 0.5 * f1 + 0.35 * f2 + 0.6 * rng.gauss(0, 1)
        a = [item(rng, f1, 5) for _ in x1]
        a[3] = 6 - a[3]  # worded negatively
        b = [item(rng, f2, 5) for _ in x2]
        c = [item(rng, fy, 5) for _ in y]
        name, email = person(rng, i)
        day, sec = 3 + i // 40, 9 * 3600 + i * 431
        ts = f"{day:02d}/03/2025 {sec // 3600:02d}:{sec // 60 % 60:02d}:{sec % 60:02d}"
        chosen = [s for s in socials if rng.random() < 0.45] or ["Instagram"]
        suggestion = rng.choice(["", "", "Tambah metode pembayaran COD",
                                 f"Pengiriman lebih cepat ke kota {i}", "Perbaiki fitur chat",
                                 f"Diskon untuk mahasiswa semester {i % 8 + 1}"])
        rows.append([ts, email, name, rng.choice(["Laki-laki", "Perempuan"]),
                     rng.choice(ages), rng.choice([2, 4, 6, 8]), ", ".join(chosen)]
                    + [words[v] for v in a + b + c] + [suggestion])
        coded.append((a, b, c))
    # A blank item (Google allows optional questions).
    rows[10][7 + 2] = ""
    coded[10][0][2] = None
    # Sent twice: same email, same answers (a later timestamp).
    dup = list(rows[5])
    dup[0] = "07/03/2025 08:00:00"
    rows.append(dup)
    coded.append(coded[5])
    # Same email, different answers.
    again = list(rows[20])
    again[0] = "07/03/2025 09:30:00"
    a2 = [min(5, v + 1) if v is not None else None for v in coded[20][0]]
    again[7:12] = [words[v] for v in a2]
    rows.append(again)
    coded.append((a2, coded[20][1], coded[20][2]))
    # Straight-lining: "Setuju" to everything.
    rows[30][7:20] = ["Setuju"] * 13
    coded[30] = ([4] * 5, [4] * 4, [4] * 4)
    write("gforms_id.csv", [header], rows, bom=True)

    def rev(a):
        return [None if v is None else (6 - v if j == 3 else v) for j, v in enumerate(a)]

    return {
        "file": "gforms_id.csv",
        "cases": len(rows),
        "constructs": {"X1": [f"X1.{i}" for i in range(1, 6)],
                       "X2": [f"X2.{i}" for i in range(1, 5)],
                       "Y": [f"Y.{i}" for i in range(1, 5)]},
        "reverse": ["X1.4"],
        "alpha": {"X1": alpha([rev(r[0]) for r in coded]),
                  "X2": alpha([r[1] for r in coded]),
                  "Y": alpha([r[2] for r in coded])},
        "checks": {"duplicate": [len(rows)], "same_respondent": [len(rows) + 1],
                   "straight_lining": [32], "incomplete": [12]},
    }


def gforms_en_grid(rng):
    """Google Forms, English: grid questions (Title [row]) on a seven-point
    agreement scale, numbers for age, checkboxes."""
    words = {7: "Strongly agree", 6: "Agree", 5: "Somewhat agree",
             4: "Neither agree nor disagree", 3: "Somewhat disagree", 2: "Disagree",
             1: "Strongly disagree"}
    sq = ["The staff are friendly", "The staff respond quickly", "The place is clean",
          "The staff understand my needs"]
    cs = ["I am happy with the service", "The service meets my expectations",
          "The price is fair for the service", "Overall I am satisfied"]
    lo = ["I will come back", "I will recommend it to my friends", "I prefer it to others"]
    header = (["Timestamp", "Email Address", "Gender", "Age", "Which apps do you use?"]
              + [f"Service Quality [{q}]" for q in sq]
              + [f"Customer Satisfaction [{q}]" for q in cs]
              + [f"Loyalty [{q}]" for q in lo])
    apps = ["Gojek", "Grab", "Maxim", "inDrive"]
    rows, coded = [], []
    for i in range(80):
        f1 = rng.gauss(0, 1)
        f2 = 0.6 * f1 + 0.8 * rng.gauss(0, 1)
        f3 = 0.6 * f2 + 0.8 * rng.gauss(0, 1)
        a = [item(rng, f1, 7, 0.9) for _ in sq]
        b = [item(rng, f2, 7, 0.9) for _ in cs]
        c = [item(rng, f3, 7, 0.9) for _ in lo]
        _, email = person(rng, i)
        sec = 8 * 3600 + i * 977
        ts = f"3/{5 + i // 30}/2025 {sec // 3600}:{sec // 60 % 60:02d}:{sec % 60:02d}"
        chosen = [x for x in apps if rng.random() < 0.5] or ["Gojek"]
        rows.append([ts, email, rng.choice(["Male", "Female"]), rng.randint(18, 35),
                     ", ".join(chosen)] + [words[v] for v in a + b + c])
        coded.append((a, b, c))
    write("gforms_en_grid.csv", [header], rows)
    return {
        "file": "gforms_en_grid.csv",
        "cases": len(rows),
        "constructs": {"SQ": [f"SQ.{i}" for i in range(1, 5)],
                       "CS": [f"CS.{i}" for i in range(1, 5)],
                       "L": [f"L.{i}" for i in range(1, 4)]},
        "reverse": [],
        "alpha": {"SQ": alpha([r[0] for r in coded]), "CS": alpha([r[1] for r in coded]),
                  "L": alpha([r[2] for r in coded])},
        "checks": {},
    }


def msforms_en(rng):
    """Microsoft Forms, English: start and completion times (speeders),
    frequency and satisfaction words, checkboxes joined with ";", no item
    codes (the person groups the items)."""
    freq = {5: "Always", 4: "Often", 3: "Sometimes", 2: "Rarely", 1: "Never"}
    sat = {5: "Very satisfied", 4: "Satisfied", 3: "Neutral", 2: "Dissatisfied",
           1: "Very dissatisfied"}
    use = ["How often do you study with the app?", "How often do you do the exercises?",
           "How often do you watch the video lessons?", "How often do you take the quizzes?"]
    st = ["How satisfied are you with the lessons?", "How satisfied are you with the exercises?",
          "How satisfied are you with the teachers?", "How satisfied are you with the price?"]
    header = (["ID", "Start time", "Completion time", "Email", "Name", "Last modified time",
               "Gender", "Which devices do you use?"] + use + st)
    devices = ["Phone", "Laptop", "Tablet", "Desktop"]
    rows, coded = [], []
    for i in range(60):
        f1 = rng.gauss(0, 1)
        f2 = 0.5 * f1 + 0.85 * rng.gauss(0, 1)
        a = [item(rng, f1, 5) for _ in use]
        b = [item(rng, f2, 5) for _ in st]
        start = 10 * 3600 + i * 600
        took = rng.randint(180, 420) if i not in (7, 33, 51) else rng.randint(20, 40)
        end = start + took

        def t(s):
            return f"4/2/25 {s // 3600}:{s // 60 % 60:02d}:{s % 60:02d}"

        name, email = person(rng, i)
        chosen = [d for d in devices if rng.random() < 0.5] or ["Phone"]
        rows.append([i + 1, t(start), t(end), email, name, "",
                     rng.choice(["Female", "Male", "Prefer not to say"]),
                     "".join(d + ";" for d in chosen)]
                    + [freq[v] for v in a] + [sat[v] for v in b])
        coded.append((a, b))
    write("msforms_en.csv", [header], rows)
    return {
        "file": "msforms_en.csv",
        "cases": len(rows),
        "group": {"USE": list(range(8, 12)), "SAT": list(range(12, 16))},
        "constructs": {"USE": [f"USE.{i}" for i in range(1, 5)],
                       "SAT": [f"SAT.{i}" for i in range(1, 5)]},
        "reverse": [],
        "alpha": {"USE": alpha([r[0] for r in coded]), "SAT": alpha([r[1] for r in coded])},
        "checks": {"speeder": [9, 35, 53]},
    }


def messy_id(rng):
    """An Excel CSV saved in an Indonesian locale: semicolons, a byte order
    mark, four-point answers written every which way, numbering-only codes
    (P1, P2…), answers off the scale, a name sent twice."""
    spell = {4: ["SS", "Sangat Setuju", "sangat setuju ", "4"],
             3: ["S", "Setuju", "setuju", "3"],
             2: ["TS", "Tidak Setuju", "tidak setuju", "2"],
             1: ["STS", "Sangat Tidak Setuju", "sts", "1"]}
    qs = ["Guru menjelaskan materi dengan jelas", "Saya memahami materi pelajaran",
          "Tugas sesuai dengan materi", "Saya aktif bertanya di kelas",
          "Saya mengerjakan tugas tepat waktu", "Saya senang belajar di sekolah"]
    header = ["Timestamp", "Nama", "JK"] + [f"P{i + 1}. {q}" for i, q in enumerate(qs)]
    rows, coded = [], []
    for i in range(50):
        f = rng.gauss(0, 1)
        a = [item(rng, f, 4, 0.6) for _ in qs]
        name, _ = person(rng, i)
        rows.append([f"2025-05-{1 + i // 20:02d} 07:{i % 60:02d}:00", name,
                     rng.choice(["L", "P"])] + [rng.choice(spell[v]) for v in a])
        coded.append(a)
    rows[4][3 + 1] = "Tidak tahu"
    coded[4][1] = None
    rows[9][3 + 5] = "-"
    coded[9][5] = None
    rows.append(list(rows[12]))
    coded.append(coded[12])
    write("messy_id.csv", [header], rows, delimiter=";", bom=True)
    return {
        "file": "messy_id.csv",
        "cases": len(rows),
        "constructs": {},
        "group": {"MB": list(range(3, 9))},
        "reverse": [],
        "alpha": {"MB": alpha(coded)},
        "checks": {"duplicate": [len(rows) + 1]},
    }


def paper_sections(rng):
    """A paper survey typed into a sheet: section headings in the first row
    over the questions in the second, answers as numbers 1–5."""
    mot = ["Saya belajar setiap hari", "Saya senang mengerjakan soal latihan",
           "Saya berusaha mendapat nilai terbaik", "Saya belajar walau tidak ada ujian"]
    pre = ["Nilai rapor saya meningkat", "Saya mampu menjawab soal ujian",
           "Saya memahami materi dengan baik"]
    top = ["No", "Nama", "Jenis Kelamin", "Motivasi Belajar", "", "", "",
           "Prestasi Belajar", "", ""]
    second = ["", "", ""] + mot + pre
    rows, coded = [], []
    for i in range(40):
        f1 = rng.gauss(0, 1)
        f2 = 0.6 * f1 + 0.8 * rng.gauss(0, 1)
        a = [item(rng, f1, 5) for _ in mot]
        b = [item(rng, f2, 5) for _ in pre]
        name, _ = person(rng, i)
        rows.append([i + 1, name, rng.choice(["Laki-laki", "Perempuan"])] + a + b)
        coded.append((a, b))
    write("paper_sections.csv", [top, second], rows)
    return {
        "file": "paper_sections.csv",
        "cases": len(rows),
        "constructs": {"MB": [f"MB.{i}" for i in range(1, 5)],
                       "PB": [f"PB.{i}" for i in range(1, 4)]},
        "reverse": [],
        "alpha": {"MB": alpha([r[0] for r in coded]), "PB": alpha([r[1] for r in coded])},
        "checks": {},
    }


def main():
    os.makedirs(OUT, exist_ok=True)
    rng = random.Random(20251130)
    expected = [gforms_id(rng), gforms_en_grid(rng), msforms_en(rng), messy_id(rng),
                paper_sections(rng)]
    for e in expected:
        e["alpha"] = {k: {"alpha": a, "n": n} for k, (a, n) in e["alpha"].items()}
    with open(os.path.join(OUT, "expected.json"), "w", encoding="utf-8") as f:
        json.dump(expected, f, indent=1, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
