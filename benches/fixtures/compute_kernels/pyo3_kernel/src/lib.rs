use pyo3::buffer::PyBuffer;
use pyo3::prelude::*;

/// Zero-copy Buffer Protocol dot product with GIL released (`py.allow_threads`).
#[pyfunction]
fn dot_product_buffer(py: Python<'_>, xs: PyObject, ys: PyObject) -> PyResult<f64> {
    let bx: PyBuffer<f64> = PyBuffer::get_bound(xs.bind(py))?;
    let by: PyBuffer<f64> = PyBuffer::get_bound(ys.bind(py))?;
    let sx = bx.as_slice(py).expect("contiguous f64 buffer required");
    let sy = by.as_slice(py).expect("contiguous f64 buffer required");
    let n = sx.len().min(sy.len());
    let ptr_x = sx.as_ptr() as *const f64;
    let ptr_y = sy.as_ptr() as *const f64;
    let acc = py.allow_threads(|| {
        let mut s = 0.0f64;
        for i in 0..n {
            // SAFETY: Python buffer remains alive for the duration of this call.
            unsafe {
                s += *ptr_x.add(i) * *ptr_y.add(i);
            }
        }
        s
    });
    Ok(acc)
}

/// `list[float]` copy-with-validation dot product with GIL released during reduction.
#[pyfunction]
fn dot_product_list(py: Python<'_>, xs: Vec<f64>, ys: Vec<f64>) -> f64 {
    py.allow_threads(|| {
        xs.iter()
            .zip(ys.iter())
            .map(|(a, b)| a * b)
            .sum::<f64>()
    })
}

#[pymodule]
fn boelen_s5_pyo3(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(dot_product_buffer, m)?)?;
    m.add_function(wrap_pyfunction!(dot_product_list, m)?)?;
    Ok(())
}
