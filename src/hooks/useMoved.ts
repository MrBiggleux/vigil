import { useEffect, useRef } from "react";

/**
 * True for the render where `order` (a key describing the list order) changed.
 *
 * Motion's `layout` animation measures every element at each render: on a list
 * refreshed every second, that is a forced layout per row per report. Passing
 * `layout={moved ? "position" : false}` measures only when rows really move.
 *
 * React tip: a ref keeps a value between renders without causing one; it is
 * updated in an effect, after the render that compared against it.
 */
export function useMoved(order: string): boolean {
  const last = useRef(order);
  const moved = last.current !== order;
  useEffect(() => {
    last.current = order;
  });
  return moved;
}
