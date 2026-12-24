// Synthetic, self-contained component served by the loopback models.
export const dashboard = `import React, { useState } from "react"

export default function Traffic() {
  const [week, setWeek] = useState(false)
  const title = "Harbor traffic"
  const counts = week
    ? [52, 67, 54, 82, 93, 67, 82]
    : [43, 56, 40, 72, 68, 80, 64]
  const total = counts.reduce((a, b) => a+b)
  return <section style={{
    color:"#282844", background:"#f4f5ff",
    borderRadius:16, padding:22
  }}>
    <small>PIER 6 · DEPARTURES</small>
    <h2 style={{marginTop:8}}>{title}</h2>
    <strong style={{fontSize:40}}>{total}</strong>
    <p>passengers this week</p>
    <div style={{display:"flex", gap:9,
      margin:"24px 0", alignItems:"flex-end"}}>
      {counts.map((n,i) => <div key={i}
        style={{flex:1, textAlign:"center"}}>
        <small>{n}</small>
        <div style={{
          height:n*1.4, margin:"7px 0",
          background:i===4?"#7162db":"#bcbafa",
          borderRadius:6
        }}/>
        <small>{"MTWTFSS"[i]}</small>
      </div>)}
    </div>
    <button onClick={()=>setWeek(!week)}
      style={{background:"#5548bd", color:"white"}}>
      {week ? "Previous week" : "Next week"}
    </button>
  </section>
}
`;

export const localEdit = dashboard.replace("Harbor traffic", "Island connections");
export const draft = dashboard.replace("Harbor traffic", "North quay · winter timetable");
export const proposal = localEdit
  .replace("Island connections", "Weekly ridership")
  .replace("passengers this week", "passengers · seven days")
  .replace("#7162db", "#178571");
