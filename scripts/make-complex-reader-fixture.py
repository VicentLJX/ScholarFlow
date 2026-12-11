"""Generate an original PDF with columns, mixed fonts, formulas, a grid and references."""
import argparse
from pathlib import Path


def text(value, x, y, font=1, size=12):
    encoded = value.encode("ascii").hex()
    return f"BT /F{font} {size} Tf 1 0 0 1 {x} {y} Tm <{encoded}> Tj ET\n"


def page_data():
    first = text("Vibration of a flexible riser", 55, 733, 2, 18)
    first += text("Methods and experimental setup", 55, 685, 2, 13)
    first += text("The flexible ", 55, 650) + text("steel riser", 119, 650, 2) + text(" was instrumented.", 177, 650)
    first += text("A camera tracked vortex-induced vibration.", 55, 622)
    first += text("The lock-in regime began at 0.8 metres per second.", 55, 598)
    first += text("The model uses ", 55, 554) + text("a", 144, 554, 3, 13) + text(" for damping.", 158, 554)
    first += text("g(x) = x^2 + 4", 140, 513, 2, 13)
    first += text("Discussion of model limitations", 336, 685, 2, 13)
    first += text("The source data are entirely synthetic.", 336, 650)
    first += text("No field instruments were used.", 336, 622)
    first += "q 0.92 0.96 0.98 rg 54 399 500 41 re f Q\n"
    first += "0.15 0.26 0.35 RG 0.7 w 54 317 500 123 re S 250 317 m 250 440 l S 405 317 m 405 440 l S 54 358 m 554 358 l S 54 399 m 554 399 l S\n"
    for label, x in (("Experiment name", 65), ("Sampling frequency", 268), ("Prediction error", 416)):
        first += text(label, x, 413, 2)
    for y, values in ((374, ("Vortex oscillation", "50 Hz", "0.12")), (333, ("Baseline control", "25 Hz", "0.31"))):
        for x, value in zip((65, 268, 416), values):
            first += text(value, x, y)

    second = text("Conclusion: the original layout is preserved.", 55, 721, 1, 14)
    # One reference is intentionally drawn before its (split) heading.
    second += text("Reference entry before the heading in the drawing stream", 55, 484)
    second += text("VIII. ", 55, 565, 2, 14) + text("Ref", 89, 565, 2, 14) + text("erences", 110, 565, 1, 14)
    second += text("[2] B. Author, Reference entry with volume 23, 2024.", 55, 452)
    third = text("Reference entry on a continuation page", 55, 731) + text("Continuation item without a numbered label.", 55, 708)
    return [first, second, third]


def create(path):
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R /Lang (en-US) >>",
        None,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>",
    ]
    children = []
    for content in page_data():
        children.append(f"{len(objects) + 1} 0 R")
        objects.append((f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
                        f"/Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {len(objects) + 2} 0 R >>").encode())
        data = content.encode()
        objects.append(f"<< /Length {len(data)} >>\nstream\n".encode() + data + b"endstream")
    objects[1] = f"<< /Type /Pages /Count {len(children)} /Kids [{' '.join(children)}] >>".encode()
    pdf = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for number, body in enumerate(objects, 1):
        offsets.append(len(pdf))
        pdf.extend(f"{number} 0 obj\n".encode() + body + b"\nendobj\n")
    xref = len(pdf)
    pdf.extend(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    pdf.extend("".join(f"{offset:010} 00000 n \n" for offset in offsets[1:]).encode())
    pdf.extend(f"trailer\n<< /Root 1 0 R /Size {len(offsets)} >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(pdf)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    create(parser.parse_args().output)
