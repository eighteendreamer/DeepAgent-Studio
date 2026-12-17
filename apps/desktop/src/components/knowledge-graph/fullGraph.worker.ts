import { buildFullGraph } from "./fullGraphData";

self.onmessage = ({ data }) => {
  const graph = buildFullGraph(data);
  self.postMessage(graph, { transfer: [
    graph.positions.buffer, graph.edges.buffer, graph.offsets.buffer, graph.neighbors.buffer,
  ] });
};
