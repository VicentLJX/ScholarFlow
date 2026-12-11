"""Write original, synthetic PDFs for macOS reader regression checks."""
import argparse
from pathlib import Path


def draw(text, x, y, font=1, size=12):
    return f"BT /F{font} {size} Tf 1 0 0 1 {x} {y} Tm <{text.encode('ascii').hex()}> Tj ET\n"


def page_content(number, width, height, pages):
    left = 54
    right = width // 2 + 16
    top = height - 65
    content = draw(f"ScholarFlow synthetic reader check - {number:03d}", left, top, 2, 17)
    content += f"0.1 0.25 0.43 RG 0.7 w {left} {top - 12} m {width - 54} {top - 12} l S\n"
    if pages <= 4 and number >= 3:
        if number == 3:
            content += draw("Discussion", left, top - 60, 2, 13)
            content += draw("This section is a synthetic layout example.", left, top - 84)
            content += draw("References", left, top - 158, 2, 13)
            top -= 158
        for index in range(1, 7):
            content += draw(f"[{index}] Synthetic Author. Reference entry {index} must remain unchanged.", left, top - index * 23)
        return content
    for column, x in enumerate((left, right)):
        content += draw(("Methods", "Results")[column], x, top - 45, 2, 13)
        for row in range(23):
            y = top - 72 - row * 20
            line = ("Mixed Serif Oblique Text", "The layout keeps both columns.",
                    "Calibri is not required for this fixture.", "Continuous scrolling paragraph.")[row % 4]
            if row == 3:
                line = f"Needle Target {number:03d} {('Left', 'Right')[column]}"
            if row == 10:
                line = f"MARKER-{number:03d}-{('L', 'R')[column]}"
            content += draw(line, x, y, (3, 1, 1, 1)[row % 4], 10 if row == 10 else 12)
    content += f"0.91 0.94 0.98 rg {left} 105 90 36 re f 0 g\n"
    content += draw("Synthetic diagram", left + 5, 119, 2, 9)
    content += draw(f"{number:03d}", width // 2, 30, 1, 10)
    return content


def create_pdf(path, pages):
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R /Lang (en-US) >>",
        None,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Times-Italic >>",
    ]
    children = []
    for number in range(1, pages + 1):
        width, height = (709, 890) if number % 7 == 0 else (612, 792)
        content = page_content(number, width, height, pages).encode()
        children.append(f"{len(objects) + 1} 0 R")
        rotation = "/Rotate 90 " if pages > 4 and number % 11 == 0 else ""
        objects.append((f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] {rotation}"
                        f"/Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {len(objects) + 2} 0 R >>").encode())
        objects.append(f"<< /Length {len(content)} >>\nstream\n".encode() + content + b"endstream")
    objects[1] = f"<< /Type /Pages /Count {pages} /Kids [{' '.join(children)}] >>".encode()
    result = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, obj in enumerate(objects, start=1):
        offsets.append(len(result))
        result.extend(f"{number} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(result)
    result.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
    result.extend("".join(f"{offset:010} 00000 n \n" for offset in offsets).encode())
    result.extend(f"trailer\n<< /Root 1 0 R /Size {len(objects) + 1} >>\nstartxref\n{xref}\n%%EOF\n".encode())
    path.write_bytes(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    create_pdf(args.output / "双栏混合字体（合成样本）.pdf", 4)
    create_pdf(args.output / "长文档120页（合成样本）.pdf", 120)
