import { forceCenter, forceCollide, forceLink, forceManyBody, forceSimulation } from "d3-force-3d";

self.onmessage = ({ data }) => {
  const { nodes, links } = data;
  const simulation = forceSimulation(nodes, 3).stop()
    .force("center", forceCenter())
    .force("link", forceLink(links).id(node => node.id).distance(38).strength(0.55))
    .force("charge", forceManyBody().strength(-55))
    .force("collision", forceCollide(node => node.radius + 3));
  simulation.tick(100);
  self.postMessage(nodes.map(({ x, y, z }) => ({ x, y, z })));
};
