"""Calcola le deviazioni di un singolo provino A1 a partire da misure reali."""
import argparse
import csv
import math
import pathlib
from statistics import mean

NOMINAL = {"X": 40., "Y": 24., "Z": 4., "Foro X": 10., "Foro Y": 10.}


def reading(value):
    try:
        x = float((value or "").strip().replace(",", "."))
    except ValueError:
        raise ValueError("Lettura mancante o non numerica") from None
    if not math.isfinite(x) or x <= 0:
        raise ValueError("Le quote devono essere positive e finite")
    return x


def analyze(stream):
    rows = {}
    delim = ";" if ";" in stream.readline() else ","
    stream.seek(0)
    for i, row in enumerate(csv.DictReader(stream, delimiter=delim), 2):
        name = row.get("quota")
        if None in row or name not in NOMINAL or name in rows:
            raise ValueError(f"Riga {i} non valida o duplicata, verifica quota e separatori")
        try:
            if reading(row.get("nominale_mm")) != NOMINAL[name]:
                raise ValueError("Quota nominale diversa dal modello")
            values = [reading(row.get(f"lettura_{j}_mm")) for j in (1, 2, 3)]
        except ValueError as exc:
            raise ValueError(f"Riga {i}, {name}. {exc}") from exc
        avg = mean(values)
        rows[name] = avg, avg - NOMINAL[name], max(values) - min(values)
    if rows.keys() != NOMINAL.keys():
        raise ValueError("Servono le cinque quote del provino")
    return rows, abs(rows["Foro X"][0] - rows["Foro Y"][0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("misure", type=pathlib.Path)
    args = parser.parse_args()
    try:
        with args.misure.open(encoding="utf-8-sig", newline="") as stream:
            rows, delta = analyze(stream)
    except (OSError, ValueError, csv.Error) as exc:
        parser.error(str(exc))
    print("Quota       Media mm    Scarto mm   Max-min mm")
    for name in NOMINAL:
        avg, error, span = rows[name]
        print(f"{name:<8} {avg:11.3f} {error:+12.3f} {span:12.3f}")
    print(f"Differenza assoluta fra diametri medi X e Y del foro  {delta:.3f} mm")


if __name__ == "__main__":
    main()
