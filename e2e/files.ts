import { browser, $ } from "@wdio/globals";

// A 72 by 48 pixel synthetic river landscape.
export const landscape =
  "iVBORw0KGgoAAAANSUhEUgAAAEgAAAAwCAIAAAA9/qu8AAAA1klEQVR42u3WvQ1CIRSG4TOOEziPFlaOYOko9q5h5xqOYG5nQWKMkAuHn8uBvMnX8oUHTgLyfC1TRoABAwZsItj7cfQzPCyo0tpkIJXKBgzYeLDd+eQyD+xL+s3YsCCpKa85LEpK52lPodU7piJFeXk3XPnnkU0Kbn3LAfZPUyqSKk5vCclFtic14v01d4ZVsQVr+8NKeCuFVmBaW7TNECyRl9hjDrZiU5VYhPm8jOV2Yc6WvdY0rCRyuF2mDLDhYPvrfcoAAwYMGDBgwIABAwYMGLA++QBpV0horx/p3gAAAABJRU5ErkJggg==";

// Generate two real PDF pages, including byte offsets. Only the second page
// matches the query. The replacement keeps the filename and changes the text.
export function guide(timetable: string) {
  const page = (stream: number) =>
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792]
     /Resources << /Font << /F1 3 0 R >> >> /Contents ${stream} 0 R >>`;
  const stream = (text: string) => {
    const body = `BT /F1 12 Tf 60 720 Td (${text}) Tj ET\n`;
    return `<< /Length ${Buffer.byteLength(body)} >>\nstream\n${body}endstream`;
  };
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [4 0 R 6 0 R] /Count 2 >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    page(5),
    stream("Visitor centre hours: Monday to Friday, 10 am to 5 pm."),
    page(7),
    stream(timetable),
  ];
  let pdf = "%PDF-1.4\n";
  const count = objects.length + 1;
  let xref = `xref\n0 ${count}\n0000000000 65535 f \n`;
  objects.forEach((object, index) => {
    xref += String(Buffer.byteLength(pdf)).padStart(10, "0") + " 00000 n \n";
    pdf += `${index + 1} 0 obj\n${object}\nendobj\n`;
  });
  return Buffer.from(
    pdf +
      xref +
      `trailer\n<< /Size ${count} /Root 1 0 R >>\nstartxref\n${Buffer.byteLength(pdf)}\n%%EOF\n`,
  );
}

// WebDriver cannot automate the OS picker or clipboard. Supply their files
// through real DOM FileLists, leaving all processing to the app.
export async function attach(
  selector: string,
  method: "drop" | "paste" | "change",
  name: string,
  type: string,
  bytes: Buffer,
) {
  await $(selector).waitForExist();
  await browser.execute(
    (selector, method, name, type, encoded) => {
      const target = document.querySelector(selector)!;
      const data = new DataTransfer();
      const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
      data.items.add(new File([bytes], name, { type }));
      const event = new Event(method, { bubbles: true, cancelable: true });
      if (method === "change") (target as HTMLInputElement).files = data.files;
      else
        Object.defineProperty(event, method === "paste" ? "clipboardData" : "dataTransfer", {
          value: data,
        });
      target.dispatchEvent(event);
    },
    selector,
    method,
    name,
    type,
    bytes.toString("base64"),
  );
}
