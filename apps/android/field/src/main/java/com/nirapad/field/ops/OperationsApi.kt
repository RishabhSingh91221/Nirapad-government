package com.nirapad.field.ops

import retrofit2.Response
import retrofit2.http.Body
import retrofit2.http.POST
import retrofit2.http.Path

data class OperationBody(val reason: String)

/** Routes from crates/server/src/app.rs: POST /v1/alerts/:id/approve and /reject. */
interface OperationsApi {
    @POST("v1/alerts/{id}/approve")
    suspend fun approveAlert(@Path("id") id: Long, @Body body: OperationBody): Response<Unit>

    @POST("v1/alerts/{id}/reject")
    suspend fun rejectAlert(@Path("id") id: Long, @Body body: OperationBody): Response<Unit>
}
