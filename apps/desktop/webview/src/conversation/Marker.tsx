import * as React from "react";
export function Marker({ image }: { readonly image: string }) {
  return (
    <img
      className="marker"
      src={`data:image/png;base64,${image}`}
      alt="The red ring marks the suggested location on the shared screenshot."
      draggable={false}
    />
  );
}
