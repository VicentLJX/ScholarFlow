"""Generate original, synthetic PDFs. No scholarly or third-party material."""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "fixtures"

def create_pdf(file, title, outline=False):
    def stream(text):
        data = f"BT /F1 19 Tf 54 705 Td ({text}) Tj 0 -38 Td /F1 11 Tf (Synthetic ScholarFlow fixture. No research content.) Tj ET\n".encode()
        return f"<< /Length {len(data)} >>\nstream\n".encode() + data + b"endstream"

    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 540 760] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        stream(title),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 540 760] /Resources << /Font << /F1 4 0 R >> >> /Contents 7 0 R >>",
        stream("Attachment preview - page two"),
    ]
    if outline:
        objects[0] = b"<< /Type /Catalog /Pages 2 0 R /Outlines 8 0 R >>"
        objects.extend([
            b"<< /Type /Outlines /First 9 0 R /Last 10 0 R /Count 2 >>",
            b"<< /Title (Overview) /Parent 8 0 R /Next 10 0 R /Dest [3 0 R /Fit] >>",
            b"<< /Title (Appendix) /Parent 8 0 R /Prev 9 0 R /Dest [6 0 R /Fit] >>",
        ])
    content = bytearray(b"%PDF-1.4\n")
    if outline:
        # Separate document objects across range boundaries with valid PDF comments.
        content.extend((b"% Synthetic fixture range-padding comment.\n") * 4400)
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(content))
        content.extend(f"{index} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(content)
    content.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        content.extend(f"{offset:010} 00000 n \n".encode())
    content.extend(f"trailer\n<< /Root 1 0 R /Size {len(objects) + 1} >>\nstartxref\n{xref}\n%%EOF\n".encode())
    (ROOT / file).write_bytes(content)


if __name__ == "__main__":
    ROOT.mkdir(exist_ok=True)
    create_pdf("ScholarFlow Sample - North Star.pdf", "North Star - local library sample")
    create_pdf("ScholarFlow Sample - Tidal Notes.pdf", "Tidal Notes - attachment sample")
    create_pdf("ScholarFlow Sample - Reading Outline.pdf", "Reading outline - synthetic fixture", outline=True)
