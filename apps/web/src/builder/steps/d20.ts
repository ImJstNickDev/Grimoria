type Vector = readonly [number, number, number];

const phi = (1 + Math.sqrt(5)) / 2;
const vertices: readonly Vector[] = [
  [-1, phi, 0], [1, phi, 0], [-1, -phi, 0], [1, -phi, 0],
  [0, -1, phi], [0, 1, phi], [0, -1, -phi], [0, 1, -phi],
  [phi, 0, -1], [phi, 0, 1], [-phi, 0, -1], [-phi, 0, 1],
];

// First vertex is the tip. Faces are ordered by value, with opposite values summing to 21.
const triangles: readonly Vector[] = [
  [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
  [11, 10, 2], [4, 11, 2], [5, 11, 4], [9, 5, 4], [1, 5, 9],
  [6, 2, 10], [7, 6, 10], [8, 6, 7], [1, 8, 7], [9, 8, 1],
  [3, 8, 9], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8],
];

function unit(x: number, y: number, z: number): Vector {
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}

function matrix(right: Vector, down: Vector, normal: Vector): string {
  const entries = [...right, 0, ...down, 0, ...normal, 0, 0, 0, 0, 1];
  return `matrix3d(${entries.map(value => +value.toFixed(7)).join(',')})`;
}

export const d20Faces = triangles.map(([tip, right, left], index) => {
  const a = vertices[tip], b = vertices[right], c = vertices[left];
  const u = unit(b[0] - c[0], b[1] - c[1], b[2] - c[2]);
  const v = unit((b[0] + c[0]) / 2 - a[0], (b[1] + c[1]) / 2 - a[1], (b[2] + c[2]) / 2 - a[2]);
  const n = unit(a[0] + b[0] + c[0], a[1] + b[1] + c[1], a[2] + b[2] + c[2]);

  return {
    value: index + 1,
    transform: matrix(u, v, n),
    // The inverse of an orthonormal basis is its transpose. It faces the tip up and the normal forward.
    orientation: matrix([u[0], v[0], n[0]], [u[1], v[1], n[1]], [u[2], v[2], n[2]]),
    basis: {u, v, n},
  };
});

const keyLight: Vector = [-.52, -.57, .637];

function dot(a: Vector, b: Vector) {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

export function faceLight(face: typeof d20Faces[number], front: typeof d20Faces[number]): string {
  const normalInView: Vector = [dot(front.basis.u, face.basis.n), dot(front.basis.v, face.basis.n), dot(front.basis.n, face.basis.n)];
  return `${Math.round(Math.max(0, dot(normalInView, keyLight)) * 80 + 17)}%`;
}
