import * as XLSX from "xlsx";
function runXlsx() { const wb = XLSX.utils.book_new(); const ws = XLSX.utils.aoa_to_sheet([[1,2]]); return ws.A1.v; }
export default function P() { return <p>{runXlsx()}</p>; }
