package com.nirapad.field.net

import retrofit2.Response
import retrofit2.http.Body
import retrofit2.http.POST

interface SyncApi {
    /**
     * The server answers 200 when every item is new and 409 when some item was already stored.
     * Both carry a SyncResponse body, but Retrofit puts the 409 body in errorBody(), so the
     * repository reads both.
     */
    @POST("v1/sync/observations")
    suspend fun submit(@Body body: SyncRequest): Response<SyncResponse>
}
