import type { JSX } from "solid-js";

export function card(children: JSX.Element, className = ""): JSX.Element { return <div class={`card ${className}`}>{children}</div>; }
export function cardHeader(children: JSX.Element, className = ""): JSX.Element { return <div class={`card-header ${className}`}>{children}</div>; }
export function cardContent(children: JSX.Element, className = ""): JSX.Element { return <div class={`card-content ${className}`}>{children}</div>; }
export function cardTitle(children: JSX.Element, className = ""): JSX.Element { return <h3 class={className}>{children}</h3>; }
export function cardDescription(children: JSX.Element, className = ""): JSX.Element { return <p class={`section-description ${className}`}>{children}</p>; }
export function badge(children: JSX.Element, variant = "default"): JSX.Element { return <span class="badge" data-variant={variant}>{children}</span>; }
export function table(children: JSX.Element): JSX.Element { return <div class="table-scroll"><table>{children}</table></div>; }
export function tableHeader(children: JSX.Element): JSX.Element { return <thead>{children}</thead>; }
export function tableBody(children: JSX.Element): JSX.Element { return <tbody>{children}</tbody>; }
export function tableRow(children: JSX.Element): JSX.Element { return <tr>{children}</tr>; }
export function tableHead(children: JSX.Element): JSX.Element { return <th>{children}</th>; }
export function tableCell(children: JSX.Element): JSX.Element { return <td>{children}</td>; }
