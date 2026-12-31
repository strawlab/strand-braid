function getPlotly() {
    if (!window.Plotly) {
        throw new Error("Plotly.js is not loaded");
    }
    return window.Plotly;
}

const cameraPlotIds = new Set();
let syncingCameraPlots = false;
let pendingLinkedFrameUpdate = null;
let linkedFrameAnimationId = 0;

function linkedFrameUpdateFromEvent(eventData) {
    if (eventData["xaxis.autorange"]) {
        return { "xaxis.autorange": true };
    }

    if (Array.isArray(eventData["xaxis.range"])) {
        return { "xaxis.range": eventData["xaxis.range"] };
    }

    if (
        eventData["xaxis.range[0]"] !== undefined
        && eventData["xaxis.range[1]"] !== undefined
    ) {
        return {
            "xaxis.range": [
                eventData["xaxis.range[0]"],
                eventData["xaxis.range[1]"],
            ],
        };
    }

    if (
        eventData["xaxis._rangeInitial[0]"] !== undefined
        && eventData["xaxis._rangeInitial[1]"] !== undefined
    ) {
        return {
            "xaxis.range": [
                eventData["xaxis._rangeInitial[0]"],
                eventData["xaxis._rangeInitial[1]"],
            ],
        };
    }

    return null;
}

function applyLinkedFrameUpdate(Plotly, sourceId, update) {
    pendingLinkedFrameUpdate = { Plotly, sourceId, update };
    if (linkedFrameAnimationId) {
        return;
    }

    linkedFrameAnimationId = requestAnimationFrame(() => {
        linkedFrameAnimationId = 0;
        const pending = pendingLinkedFrameUpdate;
        pendingLinkedFrameUpdate = null;
        if (!pending || syncingCameraPlots) {
            return;
        }

        syncingCameraPlots = true;
        const updates = [];
        cameraPlotIds.forEach((otherId) => {
            if (otherId === pending.sourceId) {
                return;
            }
            const other = document.getElementById(otherId);
            if (other) {
                updates.push(pending.Plotly.relayout(other, pending.update));
            }
        });
        Promise.allSettled(updates).finally(() => {
            syncingCameraPlots = false;
        });
    });
}

function installLinkedFrameZoom(Plotly, node, containerId) {
    if (node.dataset.linkedFrameZoom === "true") {
        return;
    }

    cameraPlotIds.add(containerId);
    node.dataset.linkedFrameZoom = "true";
    const onRangeChange = (eventData) => {
        if (syncingCameraPlots) {
            return;
        }

        const update = linkedFrameUpdateFromEvent(eventData);
        if (!update) {
            return;
        }

        applyLinkedFrameUpdate(Plotly, containerId, update);
    };

    node.on("plotly_relayouting", onRangeChange);
    node.on("plotly_relayout", onRangeChange);
}

export function clearPlot(containerId) {
    const node = document.getElementById(containerId);
    if (node && window.Plotly) {
        window.Plotly.purge(node);
        node.innerHTML = "";
    }
}

// Reprojected 3D tracks are the traces after the two detection traces.
const DETECTION_TRACE_COUNT = 2;

function reprojectionVisibility(show) {
    // "legendonly" keeps the legend entry, so each plot can still be toggled.
    return show ? true : "legendonly";
}

function reprojectionTrace(reprojection, ys, name, color, show) {
    return {
        x: reprojection.frames,
        y: ys,
        customdata: reprojection.objIds,
        name: `${name} (3D reprojected)`,
        type: "scattergl",
        mode: "lines",
        line: { color, width: 1 },
        visible: reprojectionVisibility(show),
        hovertemplate: `frame %{x}<br>${name} %{y:.2f}<br>object %{customdata}<extra>3D reprojected</extra>`,
    };
}

// `reprojection` is null, or the 3D tracks as seen by this camera: `frames`,
// `xs`, `ys` and `objIds` of equal length, with NaN where the line breaks.
export function plotCamera2d(containerId, frames, xs, ys, title, reprojection, showReprojection) {
    const Plotly = getPlotly();
    const node = document.getElementById(containerId);
    if (!node) {
        throw new Error(`Plot container not found: ${containerId}`);
    }

    const layout = {
        title: { text: title, font: { size: 14 } },
        margin: { t: 42, r: 18, b: 42, l: 52 },
        paper_bgcolor: "rgba(0,0,0,0)",
        plot_bgcolor: "rgba(0,0,0,0)",
        legend: { orientation: "h", x: 0, y: 1.15 },
        hovermode: "closest",
        dragmode: "pan",
        xaxis: {
            title: "Frame",
            showgrid: true,
            zeroline: false,
        },
        yaxis: {
            title: "Pixel",
            showgrid: true,
            zeroline: false,
        },
    };

    const config = {
        responsive: true,
        displaylogo: false,
        modeBarButtonsToRemove: ["lasso2d", "select2d"],
    };

    const traces = [
        {
            x: frames,
            y: xs,
            name: "x (detected)",
            type: "scattergl",
            mode: "markers",
            marker: { color: "#d85050", size: 4, opacity: 0.75 },
            hovertemplate: "frame %{x}<br>x %{y:.2f}<extra></extra>",
        },
        {
            x: frames,
            y: ys,
            name: "y (detected)",
            type: "scattergl",
            mode: "markers",
            marker: { color: "#3a9d68", size: 4, opacity: 0.75 },
            hovertemplate: "frame %{x}<br>y %{y:.2f}<extra></extra>",
        },
    ];
    if (reprojection) {
        traces.push(
            reprojectionTrace(reprojection, reprojection.xs, "x", "#c76a00", showReprojection),
            reprojectionTrace(reprojection, reprojection.ys, "y", "#1f6fd6", showReprojection),
        );
    }

    Plotly.react(node, traces, layout, config);
    installLinkedFrameZoom(Plotly, node, containerId);
}

// Show or hide the reprojected 3D tracks in every camera plot.
export function setReprojectionVisible(show) {
    const Plotly = getPlotly();
    cameraPlotIds.forEach((id) => {
        const node = document.getElementById(id);
        if (!node || !node.data || node.data.length <= DETECTION_TRACE_COUNT) {
            return;
        }
        const indices = node.data.map((_, index) => index).slice(DETECTION_TRACE_COUNT);
        Plotly.restyle(node, { visible: reprojectionVisibility(show) }, indices);
    });
}
